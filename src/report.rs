use crate::config::{ChildConfig, FieldConfig, KeyType, ReportConfig, SyntaxConfig, ValueType};
use calamine::{open_workbook_auto, Reader}; // 读取 xlsx；Reader 提供 sheet_names / worksheet_range
use serde_json::{Map, Value};               // 组装 JSON 对象
use std::fs::File;                          // 打开 txt
use std::io::{BufRead, BufReader};          // 流式读 txt 前 N 行
use std::path::Path;                        // 文件路径

/// 提取类型错误或 IO 错误，统一转成字符串，由 handler 决定状态码。
pub fn extract_info(cfg: &ReportConfig, path: &Path) -> Result<Value, String> {
    let lines = read_head_lines(path, cfg)?; // 只读头部前 N 行
    let mut result = Map::new();             // 输出字段收集器

    for line in &lines {                     // 逐行解析
        parse_line(line, cfg, &mut result)?; // 解析失败直接冒泡
    }                                        // for 结束

    Ok(Value::Object(result))                // 返回组装好的 info 对象
}

/// 按扩展名读取头部前 N 行；txt 流式读，xlsx 读首列。
fn read_head_lines(path: &Path, cfg: &ReportConfig) -> Result<Vec<String>, String> {
    let ext = path                           // 取扩展名
        .extension()                         // Option<&OsStr>
        .and_then(|s| s.to_str())            // 非 UTF-8 则跳过
        .unwrap_or("")                       // 兜底空串
        .to_ascii_lowercase();               // 统一小写

    match ext.as_str() {                     // 按扩展名分支
        "txt" => {                           // 纯文本：按配置编码流式读前 N 行
            let encoding = encoding_rs::Encoding::for_label(cfg.encoding.as_bytes()) // 按名字取编码
                .ok_or_else(|| format!("不支持的编码: {}", cfg.encoding))?; // 未知编码报错
            let file = File::open(path)      // 打开文件
                .map_err(|e| format!("打开报告文件失败: {e}"))?; // 失败转字符串错误
            let mut reader = BufReader::new(file); // 带缓冲，避免逐字节读
            let mut out = Vec::new();        // 收集头部行
            for _ in 0..cfg.scan_lines {     // 只读前 N 行
                let mut bytes = Vec::new();  // 当前行的原始字节
                let n = reader.read_until(b'\n', &mut bytes) // 读到换行符为止
                    .map_err(|e| format!("读取报告文件失败: {e}"))?; // 读失败冒泡
                if n == 0 { break; }          // 文件末尾，停止
                let (decoded, _, _) = encoding.decode(&bytes); // 按配置编码解码（忽略 BOM）
                let line = decoded.trim_end_matches(['\r', '\n']).to_string(); // 去行尾换行符
                out.push(line);              // 收进行列表
            }                                // for 结束
            Ok(out)                          // 返回头部行
        }                                    // 分支结束
        "xlsx" => {                          // Excel：用 calamine 读首列前 N 行
            let mut workbook = open_workbook_auto(path) // 自动识别 xlsx/xls
                .map_err(|e| format!("打开 xlsx 失败: {e}"))?; // 失败转字符串错误
            let names = workbook.sheet_names().to_vec(); // 取工作表列表并克隆，避免借用冲突
            let sheet = names.first()        // 取第一个工作表
                .ok_or_else(|| "xlsx 中没有工作表".to_string())?; // 没有表则报错
            let range = workbook             // 借用 workbook
                .worksheet_range(sheet)      // 读取工作表 range
                .map_err(|e| format!("读取工作表失败: {e}"))?; // 失败转字符串错误

            let mut out = Vec::new();        // 收集头部行
            for row in range.rows().take(cfg.scan_lines) { // 只取前 N 行
                let cell = row.first()       // 第一列就是头部文本所在列
                    .map(|c| c.to_string())  // Data 转字符串
                    .unwrap_or_default();    // 空行用空串
                out.push(cell);              // 收进行列表
            }                                // for 结束
            Ok(out)                          // 返回头部行
        }                                    // 分支结束
        other => Err(format!("不支持的报告文件扩展名: {other}")), // 其他类型不支持
    }                                        // match 结束
}

/// 按 prefixes 把一行切成多个字段段；每段是 "前缀 + 内容"，前缀已被剥掉。
/// 例如 "* Lot No. : A   * 厚度: 13" 切成 ["Lot No. : A", "厚度: 13"]。
fn split_by_prefixes<'a>(line: &'a str, prefixes: &[String]) -> Vec<&'a str> {
    if prefixes.is_empty() {                 // 没配前缀时整行作为一段
        return vec![line.trim()];            // 返回整行
    }                                        // if 结束

    // 找出每个前缀在行中出现的所有位置，按位置排序。
    let mut marks: Vec<(usize, usize)> = Vec::new(); // (位置, 前缀长度)
    for p in prefixes {                      // 逐个前缀
        let mut from = 0;                    // 从行首开始找
        while let Some(i) = line[from..].find(p.as_str()) { // 找下一个出现位置
            let pos = from + i;              // 绝对位置
            marks.push((pos, p.len()));      // 记录位置和长度
            from = pos + p.len();            // 从该前缀之后继续找
        }                                    // while 结束
    }                                        // for 结束
    marks.sort_by_key(|(pos, _)| *pos);      // 按位置排序

    if marks.is_empty() {                    // 行里没有任何前缀标记
        return vec![line.trim()];            // 整行作为一段
    }                                        // if 结束

    let mut out = Vec::new();                // 收集字段段
    for (idx, (pos, len)) in marks.iter().enumerate() { // 逐个标记
        let next_pos = marks.get(idx + 1).map(|(p, _)| *p).unwrap_or(line.len()); // 下一个标记位置
        let segment = &line[pos + len..next_pos]; // 两个标记之间的内容
        if !segment.trim().is_empty() {      // 非空段
            out.push(segment.trim());        // 收进结果
        }                                    // if 结束
    }                                        // for 结束
    out                                      // 返回字段段列表
}

/// 按 sep 切分：若配置是纯空格，则按“连续 N 个及以上空格”切；否则按字面量切。
fn split_fields(line: &str, sep: &str) -> Vec<String> {
    let n = sep.chars().count();             // 分隔符长度，决定连续空格数
    let only_spaces = n > 0 && sep.chars().all(|c| c == ' '); // 是否纯空格

    if !only_spaces {                        // 字面量分隔符
        return line                          // 直接按字符串切
            .split(sep)                      // 字面量切分
            .map(|s| s.trim().to_string())   // 去两侧空白
            .filter(|s| !s.is_empty())       // 丢弃空片段
            .collect();                      // 返回 Vec
    }                                        // if 结束

    let mut out = Vec::new();                // 收集切分结果
    let mut cur = String::new();             // 当前片段缓冲
    let mut run = 0usize;                    // 当前连续空格计数

    for ch in line.chars() {                 // 逐字符扫描
        if ch == ' ' {                       // 空格，累加计数
            run += 1;                        // 计数加一
            continue;                        // 不写入缓冲
        }                                    // if 结束
        if run >= n {                        // 连续空格达到阈值，视为分隔符
            if !cur.trim().is_empty() {      // 当前片段非空
                out.push(cur.trim().to_string()); // 收进结果
            }                                // if 结束
            cur.clear();                     // 清空缓冲
        } else {                             // 不足阈值，空格是内容的一部分
            for _ in 0..run { cur.push(' '); } // 原样补回空格
        }                                    // if / else 结束
        run = 0;                             // 重置计数
        cur.push(ch);                        // 写入当前字符
    }                                        // for 结束

    if !cur.trim().is_empty() {              // 缓冲非空
        out.push(cur.trim().to_string());    // 收进结果
    }                                        // if 结束
    out                                      // 返回切分结果
}

/// 在字符串里找第一个出现的分隔符，返回 (前, 后)；没找到返回 None。
fn split_once_any<'a>(s: &'a str, seps: &[String]) -> Option<(&'a str, &'a str)> {
    let mut best: Option<(usize, &str)> = None; // 记录最早出现的位置和分隔符
    for sep in seps {                        // 逐个分隔符检查
        if let Some(i) = s.find(sep.as_str()) { // 找到该分隔符
            if best.map_or(true, |(pos, _)| i < pos) { // 比当前最早位置更早
                best = Some((i, sep.as_str())); // 更新最早位置
            }                                // if 结束
        }                                    // if 结束
    }                                        // for 结束
    best.map(|(i, sep)| (&s[..i], &s[i + sep.len()..])) // 切成前后两段
}

/// 解析一行：先按 prefixes 切成字段段，再逐段识别单值字段或二级字段。
fn parse_line(line: &str, cfg: &ReportConfig, out: &mut Map<String, Value>) -> Result<(), String> {
    let syn = &cfg.syntax;                   // 借用分隔符规则
    let segments = split_by_prefixes(line, &syn.prefixes); // 按前缀切字段段
    if segments.is_empty() {                 // 空行直接跳过
        return Ok(());                       // 无需解析
    }                                        // if 结束

    for seg in &segments {                   // 逐个字段段处理
        // 第一步：尝试识别单值字段（按 pairSeparators 切键值，键命中 fields 的 source）。
        if let Some((key, value)) = split_once_any(seg, &syn.pair_separators) {
            let key = key.trim();            // 去键两侧空白
            if let Some((out_name, field)) = cfg.fields.iter().find(|(_, f)| f.source == key) { // 按源键反查
                if field.key_type.is_none() && field.children.is_none() { // 单值字段
                    let raw = value.trim();  // 去值两侧空白
                    if !raw.is_empty() {     // 空值跳过（源报告里可能有空的 规格/厚度 等）
                        let converted = convert_value(raw, field.value_type.as_ref(), out_name)?; // 类型转换
                        out.insert(out_name.clone(), converted); // 用输出名（HashMap 的键）写入
                    }                        // if 结束
                    continue;                // 处理下一段
                }                            // if 结束
            }                                // if 结束
        }                                    // if let 结束

        // 第二步：尝试识别二级字段（按 subMarker 切成一级名 + 二级串）。
        if let Some(mark_pos) = seg.find(&syn.sub_marker) { // 找分界标记
            let name = seg[..mark_pos].trim(); // 标记前是一级名
            let rest = seg[mark_pos + syn.sub_marker.len()..].trim(); // 标记后是二级串
            if let Some((out_name, field)) = cfg.fields.iter().find(|(_, f)| f.source == name) { // 按源键反查
                let pairs = split_sub_items(rest, syn); // 拆二级项
                let obj = build_sub_object(&pairs, field, syn, out_name)?; // 组装二级对象
                out.insert(out_name.clone(), Value::Object(obj)); // 写入结果
                continue;                    // 处理下一段
            }                                // if 结束
        }                                    // if 结束

        // 未识别的段：忽略（白名单之外的内容不输出）。
    }                                        // for 结束
    Ok(())                                   // 解析成功
}

/// 拆二级串为 (子键, 子值) 列表：先按 fieldSeparator 切成块，再按 subItemSeparator 切成项。
fn split_sub_items(rest: &str, syn: &SyntaxConfig) -> Vec<(String, String)> {
    // 第一层：按 fieldSeparator（连续空格或字面量）切成块。
    let blocks = split_fields(rest, &syn.field_separator); // Vec<String>，块已 trim
    let mut pairs = Vec::new();          // 收集键值对

    for block in &blocks {               // 逐块处理
        // 第二层：块内按 subItemSeparator 切成项；若与 fieldSeparator 相同则不再切。
        let items: Vec<&str> = if syn.sub_item_separator == syn.field_separator || syn.sub_item_separator.is_empty() {
            vec![block.as_str()]         // 不再切，整块作为一项
        } else {                         // 不同的分隔符
            block.split(syn.sub_item_separator.as_str()) // 按子项分隔符切
                .filter(|s| !s.trim().is_empty()) // 丢弃空片段
                .collect()               // 收集
        };                               // if / else 结束

        for item in items {              // 逐项处理
            if let Some((k, v)) = split_once_any(item, std::slice::from_ref(&syn.sub_pair_separator)) { // 拆键值
                pairs.push((k.trim().to_string(), v.trim().to_string())); // 收进结果
            }                            // if 结束
        }                                // for 结束
    }                                    // for 结束
    pairs                                // 返回键值对列表
}

/// 组装二级对象：数字键模式或命名键模式。
fn build_sub_object(
    pairs: &[(String, String)],              // 子键值列表
    field: &FieldConfig,                     // 字段配置
    syn: &SyntaxConfig,                      // 分隔符规则
    out_name: &str,                          // 输出字段名，用于报错
) -> Result<Map<String, Value>, String> {    // 返回 JSON 对象或错误
    let mut obj = Map::new();                // 收集结果
    for (key, value) in pairs {              // 逐项处理
        insert_sub_pair(&mut obj, key, value, field, syn, out_name)?; // 复用单条插入逻辑
    }                                        // for 结束
    Ok(obj)                                  // 返回对象
}

/// 把一条二级键值对插入对象：按 keyType 规范化键，或按 children 映射键。
fn insert_sub_pair(
    obj: &mut Map<String, Value>,            // 目标对象
    raw_key: &str,                           // 原始子键
    raw_value: &str,                         // 原始子值
    field: &FieldConfig,                     // 字段配置
    syn: &SyntaxConfig,                      // 分隔符规则
    out_name: &str,                          // 输出字段名，用于报错
) -> Result<(), String> {                    // 成功或错误
    // 剥噪声前缀：逐个尝试 subKeyStrip，命中就剥掉。
    let mut key = raw_key.trim();            // 去键两侧空白
    for p in &syn.sub_key_strip {            // 逐个噪声前缀
        if let Some(rest) = key.strip_prefix(p.as_str()) { // 命中
            key = rest.trim();               // 剥掉并去空白
            break;                           // 只剥一次
        }                                    // if 结束
    }                                        // for 结束

    if let Some(children) = &field.children { // 命名键模式
        let Some(child) = children.get(key) else { // 查子字段映射
            return Ok(()); // 未在 children 中配置的子键直接丢弃（白名单语义）
        };                                   // let-else 结束
        let (target, type_override) = match child { // 取输出名和类型覆盖
            ChildConfig::Rename(name) => (name.as_str(), None), // 只重命名
            ChildConfig::Detailed { target, value_type } => (target.as_str(), value_type.as_ref()), // 带配置
        };                                   // match 结束
        let vt = type_override.or(field.value_type.as_ref()) // 优先子字段类型，否则外层默认
            .ok_or_else(|| format!("字段 {out_name} 的二级键 {key} 缺少类型配置"))?; // 兜底报错
        let converted = convert_value(raw_value.trim(), Some(vt), out_name)?; // 类型转换
        obj.insert(target.to_string(), converted); // 写入对象
        return Ok(());                       // 完成
    }                                        // if 结束

    // 数字键模式：按 keyType 规范化键。
    let normalized = match field.key_type.as_ref() { // 取 keyType
        Some(KeyType::String) => key.to_string(), // 原样保留
        Some(KeyType::Int) => {                  // 按整数规范化
            let n = key.parse::<i64>()           // 解析成 i64
                .map_err(|e| format!("字段 {out_name} 的二级键 {key} 不是合法整数: {e}"))?; // 失败报错
            n.to_string()                        // 转回字符串键
        }                                        // 分支结束
        Some(KeyType::Float) => {                // 按浮点数规范化
            let n = key.parse::<f64>()           // 解析成 f64
                .map_err(|e| format!("字段 {out_name} 的二级键 {key} 不是合法数字: {e}"))?; // 失败报错
            n.to_string()                        // 转回字符串键
        }                                        // 分支结束
        None => key.to_string(),                 // 没配 keyType 时原样保留
    };                                           // match 结束

    let converted = convert_value(raw_value.trim(), field.value_type.as_ref(), out_name)?; // 类型转换
    obj.insert(normalized, converted);           // 写入对象
    Ok(())                                       // 完成
}

/// 按 ValueType 转换值：string 原样，int/float 剥单位后解析，bool 识别 true/false。
fn convert_value(
    raw: &str,                               // 原始值文本
    vt: Option<&ValueType>,                  // 目标类型
    name: &str,                              // 字段名，用于报错
) -> Result<Value, String> {                 // 返回 JSON 值或错误
    let vt = vt.ok_or_else(|| format!("字段 {name} 缺少类型配置"))?; // 没类型则报错

    match vt {                               // 按类型分支
        ValueType::String => Ok(Value::String(raw.trim().to_string())), // 字符串原样
        ValueType::Int => {                  // 整数
            let num = strip_unit(raw)        // 剥掉尾随单位
                .parse::<i64>()              // 解析成 i64
                .map_err(|e| format!("字段 {name} 的值 {raw} 不是合法整数: {e}"))?; // 失败报错
            Ok(Value::from(num))             // 返回整数 JSON
        }                                    // 分支结束
        ValueType::Float => {                // 浮点数
            let num = strip_unit(raw)        // 剥掉尾随单位
                .parse::<f64>()              // 解析成 f64
                .map_err(|e| format!("字段 {name} 的值 {raw} 不是合法数字: {e}"))?; // 失败报错
            Ok(Value::from(num))             // 返回浮点 JSON
        }                                    // 分支结束
        ValueType::Bool => {                 // 布尔
            match strip_unit(raw).to_ascii_lowercase().as_str() { // 转小写比较
                "true" | "1" => Ok(Value::Bool(true)),  // 真
                "false" | "0" => Ok(Value::Bool(false)), // 假
                other => Err(format!("字段 {name} 的值 {other} 不是合法布尔值")), // 其他值报错
            }                                // match 结束
        }                                    // 分支结束
    }                                        // match 结束
}

/// 剥掉值尾部的单位标记，如 "15515.0[m]" -> "15515.0"。
fn strip_unit(raw: &str) -> &str {           // 输入可能带单位的字符串
    let s = raw.trim();                      // 去两侧空白
    if let Some(i) = s.rfind('[') {          // 找最后一个左方括号
        if s.ends_with(']') && i > 0 {       // 且以右方括号结尾
            return s[..i].trim();            // 截掉单位部分
        }                                    // if 结束
    }                                        // if 结束
    s                                        // 没有单位则原样返回
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::*;
    use toml::from_str;

    fn make_config() -> ReportConfig {
        let toml = r#"
enabled = true
scan_lines = 7
extensions = ["txt", "xlsx"]
[syntax]
prefixes = ["*"]
pairSeparators = [":", "："]
fieldSeparator = "  "
subMarker = "-"
subItemSeparator = " "
subPairSeparator = ":"
subKeyStrip = ["-"]
[fields]
lotNo = { source = "Lot No.", type = "string" }
thickness = { source = "厚度", type = "int" }
length = { source = "长度", type = "float" }
totalDefects = { source = "缺陷总数量", type = "int" }
defectType = { source = "Defect Type", type = "string", keyType = "int" }
typeCounts = { source = "Type 缺陷数量", type = "int", keyType = "int" }
thresholdTop = { source = "Threshold / 上表面", type = "int", children = {
    "明缺陷阈值" = { target = "brightThreshold" },
    "原版阈值" = { target = "originalThreshold" },
    LRC = { target = "lrc" }
} }
"#;
        from_str::<ReportConfig>(toml).unwrap()
    }

    #[test]
    fn test_parse_txt_header() {
        let cfg = make_config();
        let lines = vec![
            " * Lot No. : A03A35D26110605S2   * 设备名称 : CNSH   * 厚度: 13".to_string(),
            " * 长度:15515.0[m] * 缺陷总数量:33350 * Type 缺陷数量 -1:0156 2:0399 3:2564".to_string(),
            " * Threshold / 上表面 - 明缺陷阈值:20   原版阈值:18   LRC:25".to_string(),
            " * Defect Type - 1:针孔 2:压坑 3:折皱".to_string(),
        ];
        let mut result = Map::new();
        for line in &lines { parse_line(line, &cfg, &mut result).unwrap(); }
        println!("{}", serde_json::to_string_pretty(&Value::Object(result.clone())).unwrap());
        assert_eq!(result.get("lotNo").unwrap(), "A03A35D26110605S2");
        assert_eq!(result.get("thickness").unwrap(), 13);
        assert_eq!(result.get("length").unwrap(), 15515.0);
        assert_eq!(result.get("totalDefects").unwrap(), 33350);
        let tc = result.get("typeCounts").unwrap().as_object().unwrap();
        assert_eq!(tc.get("1").unwrap(), 156);
        assert_eq!(tc.get("2").unwrap(), 399);
        let tt = result.get("thresholdTop").unwrap().as_object().unwrap();
        assert_eq!(tt.get("brightThreshold").unwrap(), 20);
        assert_eq!(tt.get("lrc").unwrap(), 25);
        let dt = result.get("defectType").unwrap().as_object().unwrap();
        assert_eq!(dt.get("1").unwrap(), "针孔");
    }
}
