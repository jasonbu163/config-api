# config-api

[English](README.md) | **简体中文**

一个跑在内网的小 HTTP 服务，做三件事：**按请求改写纯文本配置文件里的字段值**、**按文件名从指定目录下载文件**、**读取报告头部信息并查询最新生成的文件**。不需要数据库，目标机器不用装 Python / JVM / Rust。

![rust](https://img.shields.io/badge/rust-1.85%2B-orange)
![axum](https://img.shields.io/badge/axum-0.8-blue)
![license](https://img.shields.io/badge/license-MIT-green)

> 功能已完整实现，可直接部署使用。想按阶段学习代码是怎么一步步写出来的，见文末「文档索引」。

## 功能一览

- 读取配置：`GET /api/config`
- 修改单个字段：`POST /api/config/update`
- 批量修改，全成功或全不改：`POST /api/config/batch-update`
- 字段白名单：只有 `config.toml` 里列出的字段能改
- 写入前自动生成 `.bak` 备份；写临时文件再原子替换，不会留下半截文件
- 下载文件：`GET /download/{name}`，只给编号也能找到带时间戳前缀的文件
- 先查再下：`POST /api/download/check`，返回是否存在、数量和文件名列表
- 查最新文件：`GET /api/download/latest`，返回最新文件的任务号、创建/修改时间，供 watchdog 轮询
- 读报告头部：`GET /get_info/{task_no}?type=txt|xlsx`，只解析头部摘要，不返回缺陷明细
- 报告字段映射、分隔符、类型全在 `config.toml` 里配，白名单语义（未配置的不输出）
- 下载目录、允许的文件类型、大小上限都在 `config.toml` 里配
- 启动期校验：配置写错立刻退出，不会带病运行
- 内置 Swagger UI：浏览器打开 `/docs/` 就能看到七个接口的文档，离线可用

## 工作原理

```mermaid
flowchart TD
    A[客户端请求] --> B{路由判断}

    B -->|/api/config| C[读取字段]
    B -->|/api/config/update| D[更新字段]
    B -->|/api/config/batch-update| D
    B -->|/download/name| E[下载文件]
    B -->|/api/download/check| F[查询是否存在]
    B -->|/api/download/latest| Q[查最新文件]
    B -->|/get_info/task_no| R[读报告头部]

    C --> G[读写锁]
    D --> G
    G --> H[白名单校验 → 保真改写 → .bak 备份 → 原子替换]
    H --> I[(目标 txt)]

    K[(downloads 目录)] --> J[扫描候选文件]
    E --> J
    F --> J
    Q --> J
    J --> L[两级精确匹配<br/>全名 → 末段]
    L --> M{候选数}
    M -->|0| N[404]
    M -->|1| O[文件流下载]
    M -->|多个| P[409 + 候选列表]

    Q --> T[按创建/修改时间排序<br/>取最新一个]
    T --> U[返回 task_no + 时间]
    R --> V[按配置解析头部<br/>白名单字段映射]
    V --> W[返回 info JSON]

    S[(config.toml)] -.-> G
    S -.-> J
    S -.-> T
    S -.-> V
```

三条主线：配置改写经过读写锁、白名单和原子替换；下载走目录扫描和两级精确匹配；报告接口读头部或查最新文件。`config.toml` 同时决定能改哪些字段、从哪些目录下载、允许哪些类型、报告怎么解析。

另外有一个独立的 Swagger UI 路由 `/docs/`，它读取服务自己生成的 OpenAPI JSON（`/openapi.json`），不参与上面两条业务主线。

## 你会拿到什么

部署包只需要这几样：

```text
config-api/
├── config-api.exe      # Linux / macOS 为 config-api，无 .exe 后缀
├── config.toml         # 所有行为都在这里配
├── data/
│   ├── SmartViewConfig.txt   # 被改写的目标文件（换成你的真实文件）
│   └── downloads/            # 可被下载的文件放这里（示例文件可删）
└── README.md
```

目标机器**不需要任何运行环境**。把目录整体拷过去，改完 `config.toml` 就能跑。

## 快速开始

### 1. 改配置

打开 `config.toml`，至少确认三处：

- `[server].host`：只在本机用就保持 `127.0.0.1`；局域网其他机器要访问，写本机内网 IP（如 `192.168.1.10`）
- `[files].base_dir` 和 `file_name`：指向要改写的那个 txt
- `[download].roots`：指向允许下载的目录

> **Windows 路径里的反斜杠要写两遍**：`C:\\SmartView\\config`。写单反斜杠会解析失败。

### 2. 启动

Windows：双击 `config-api.exe`，或在 PowerShell 里运行：

```powershell
.\config-api.exe
```

开发机上也可以直接 `cargo run`。服务默认监听 `http://127.0.0.1:18981`。

想用另一份配置文件（比如测试用）：

```powershell
.\config-api.exe D:\config-api\config-test.toml
```

### 3. 验证

```bash
curl http://127.0.0.1:18981/api/config
```

看到 `{"ok":true,"file":"...","fields":[...]}` 就说明起来了。浏览器打开 `http://127.0.0.1:18981/docs/` 能看到接口文档，说明服务完全正常。

### 4. 停止

在运行窗口按 `Ctrl+C`；双击启动的窗口直接关掉即可。

## 配置文件详解

`config.toml` 和程序放在同一个目录。**相对路径都基于 `config.toml` 所在目录解析**，不是基于你双击程序时的工作目录。拼错任何键名都会启动失败。

```toml
[server]
host = "127.0.0.1"
port = 18981

[files]
base_dir = "./data"
file_name = "SmartViewConfig.txt"
backup = true

[allowed_fields]
fields = ["Thickness", "Temper", "Alloy", "Entry Width", "Exit Width", "DataName"]

[cors]
allowed_origins = []
allow_credentials = false

[download]
text_encoding = "gbk"
output_encoding = "utf-8-bom"
enabled = true
roots = ["./data/downloads"]
separator = "_"
extensions = ["txt", "csv", "xls", "xlsx"]
case_insensitive = true
max_file_size = 104857600
allow_subdirs = false
follow_symlinks = false

# 最新文件查询（watchdog 轮询用）
[download.latest]
enabled = true
time_source = "created"      # created | modified

# 报告头部信息解析
[report]
enabled = true
scan_lines = 7               # 只读头部前 N 行
encoding = "gbk"             # txt 编码：utf-8 / gbk / gb18030 / shift_jis
extensions = ["txt", "xlsx"]

[report.syntax]
prefixes = ["*"]
pairSeparators = [":", "："]
fieldSeparator = "  "
subMarker = "-"
subItemSeparator = " "
subPairSeparator = ":"
subKeyStrip = ["-"]

[report.fields]
lotNo = { source = "Lot No.", type = "string" }
thickness = { source = "厚度", type = "int" }
length = { source = "长度", type = "float" }
typeCounts = { source = "Type 缺陷数量", type = "int", keyType = "int" }
thresholdTop = { source = "Threshold / 上表面", type = "int", children = {
    "明缺陷阈值" = { target = "brightThreshold" },
    "原版阈值" = { target = "originalThreshold" },
} }
# ……其余字段见项目里的 config.toml
```

### 服务与文件

| 配置项 | 说明 |
|---|---|
| `server.host` | 监听 IP。必须写 IP，不能写域名。局域网访问写具体内网 IP |
| `server.port` | 端口，不能为 `0`。默认 `18981` |
| `files.base_dir` | 目标文件所在目录，启动时会检查存在 |
| `files.file_name` | 只写文件名，不能写路径 |
| `files.backup` | `true` 时每次改写前生成同目录 `.bak` |

### 可改字段白名单

`allowed_fields.fields` 列出允许通过接口修改的字段名。不在列表里的字段一律 400 拒绝。写接口只改 `@字段` 下面那一行的值，注释、空行、行尾风格原样保留。

### 下载设置

TXT/CSV 下载按 text_encoding 解码，输出带 BOM 的 UTF-8。省略这两个编码配置项时原样下载。每次转换需临时磁盘空间，非法编码返回 HTTP 500。其他文件原样下载。

| 配置项 | 说明 |
|---|---|
| `download.enabled` | `false` 时不注册下载和查询接口 |
| `download.roots` | 允许下载的目录，可写多个；只从这些目录里找文件 |
| `separator` | 文件名切分符，默认 `_` |
| `extensions` | 允许的文件类型，小写、不带点。不在这个列表里的文件既不会被匹配也不会被下载 |
| `case_insensitive` | `true` 时忽略大小写，避免 Windows / Linux 行为不一致 |
| `max_file_size` | 单文件字节上限，超过就跳过；`0` 表示不限 |
| `allow_subdirs` | `false` 只扫目录顶层，`true` 递归子目录 |
| `follow_symlinks` | 保持 `false`，避免通过链接读到目录外的文件 |

### 最新文件查询设置

| 配置项 | 说明 |
|---|---|
| `download.latest.enabled` | `false` 时不注册 `/api/download/latest` |
| `download.latest.time_source` | 排序依据：`created`（文件创建时间，推荐）或 `modified`（修改时间）；创建时间读不到时自动回退到修改时间 |

### 报告头部解析设置

| 配置项 | 说明 |
|---|---|
| `report.enabled` | `false` 时不注册 `/get_info/{task_no}` |
| `report.scan_lines` | 只读文件头部前 N 行，不扫全文；默认 `7` |
| `report.encoding` | txt 文件编码，支持 `utf-8` / `gbk` / `gb18030` / `shift_jis`；默认 `utf-8`，本项目样例是 GBK |
| `report.extensions` | 允许解析的扩展名，如 `["txt", "xlsx"]` |
| `report.syntax.prefixes` | 字段起始标记，如 `["*"]`；行内每个标记开始一个新字段 |
| `report.syntax.pairSeparators` | 键值分隔符，可配多个，如 `[":", "："]` |
| `report.syntax.fieldSeparator` | 二级项之间的分隔；纯空格字符串表示“连续 N 个及以上空格” |
| `report.syntax.subMarker` | 一级/二级分界，如 `"-"` |
| `report.syntax.subItemSeparator` | 二级项内部再切分 |
| `report.syntax.subPairSeparator` | 二级键值分隔符 |
| `report.syntax.subKeyStrip` | 剥噪声前缀，如 `["-"]` 用于把 `-1:0156` 处理成键 `1` |

`[report.fields]` 是字段映射表：**键是输出字段名，`source` 是文件里识别到的原始键名，`type` 是值类型**（只有 `string` / `int` / `float` / `bool` 四种）。没列进表的字段一律不输出，是白名单语义。

二级字段有四种写法，互斥：

```toml
# 1. 一级单值
thickness = { source = "厚度", type = "int" }

# 2. 二级数字键：keyType 保留 "1"、"2" 这样的键
defectType = { source = "Defect Type", type = "string", keyType = "int" }

# 3. 二级命名键：children 把中文键映射成输出键
thresholdTop = { source = "Threshold / 上表面", type = "int", children = {
    "明缺陷阈值" = { target = "brightThreshold" },
    LRC = { target = "lrc" },
} }

# 4. children 里每项可带独立 type，不写则沿用外层 type
thresholdWithString = { source = "某字段", type = "int", children = {
    "名称" = { target = "name", type = "string" },
} }
```

`keyType` 和 `children` 不能同时配置。`keyType` 可选 `int` / `string` / `float`（`float` 实际很少用），它描述的是**二级键的形态**，不是值的类型。

### 浏览器跨域（一般不用改）

`[cors].allowed_origins` 留空数组表示只允许同源。有前端页面要跨域调用时，把页面地址写进去，例如 `["http://localhost:5173"]`。CORS 不是鉴权，别拿它当安全边界。

## 目标文件格式

被改写的 txt 是「`@字段名` 一行 + 值一行」：

```text
# 设备配置，请勿手改
@DataName
TT26071311A002

@Thickness
25
@Temper
T3
```

- 以 `@` 开头的行是字段名，紧跟着的下一行是值
- 注释、空行、行尾（CRLF / LF）原样保留，只替换值那一行
- 同一个字段出现两次会拒绝修改，避免改错
- 值不能含换行，也不能以 `@` 开头
- 文件请保存为 UTF-8；GBK 文件会乱码

## 下载文件怎么用

目录里有这样一个文件：

```text
data/downloads/20231123_164957_AS9283331.xlsx
```

下面三种请求都能取到它：

```bash
# 只给编号和类型（推荐）
curl -OJ http://127.0.0.1:18981/download/AS9283331.xlsx

# 只给编号，类型由配置里的 extensions 决定
curl -OJ http://127.0.0.1:18981/download/AS9283331

# 给完整文件名
curl -OJ http://127.0.0.1:18981/download/20231123_164957_AS9283331.xlsx
```

匹配规则只有两级，都是**精确比较**，没有模糊搜索：

1. 请求名等于完整文件名
2. 请求名等于按 `separator` 切出来的最后一段；只给编号时也允许和“末段去扩展名”比较

结果判定固定为：0 个候选返回 404；1 个返回文件；**多个一律返回 409 并列出候选全名，不会偷偷挑一个**。比如同目录下还有 `..._AS9283331.csv`，只给 `AS9283331` 就会返回 409，这时用完整文件名再请求一次即可。

下载响应带 `Content-Disposition: attachment`，浏览器会当作附件保存，中文文件名不会乱码。

## HTTP 接口

所有 JSON 接口的端口都是 `18981`（除非你改了配置）。

### 读取配置字段

```bash
curl http://127.0.0.1:18981/api/config
```

```json
{"ok":true,"file":"./data/SmartViewConfig.txt","fields":[{"name":"Thickness","value":"25"}]}
```

### 改一个字段

```bash
curl -X POST http://127.0.0.1:18981/api/config/update \
  -H "Content-Type: application/json" \
  -d '{"name":"Thickness","value":"25"}'
```

```json
{"ok":true,"file":"./data/SmartViewConfig.txt","applied":["Thickness"],"count":1}
```

### 批量改

任一项不合法或字段不存在，整个文件保持原样。

```bash
curl -X POST http://127.0.0.1:18981/api/config/batch-update \
  -H "Content-Type: application/json" \
  -d '{"items":[{"name":"Thickness","value":"25"},{"name":"Temper","value":"T3"}]}'
```

### 查文件在不在（不下载）

```bash
curl -X POST http://127.0.0.1:18981/api/download/check \
  -H "Content-Type: application/json" \
  -d '{"name":"A12331","type":"xls"}'
```

```json
{"exist":true,"count":1,"files":["20231209_120312_A12331.xls"]}
```

`type` 可省略；省略时返回所有类型。`files` 永远是数组，`count` 永远是数字；没找到是 `{"exist":false,"count":0,"files":[]}`，状态码仍是 200。`type` 必须是 `extensions` 里配过的类型，否则 400。

### 查最新生成的文件

```bash
curl "http://127.0.0.1:18981/api/download/latest?type=xlsx"
```

```json
{
  "ok": true,
  "file": {
    "name": "20250824_111959_0824-001.xlsx",
    "task_no": "0824-001",
    "created": "2026-11-24 11:54:57",
    "modified": "2026-11-24 11:44:48",
    "time_source": "created",
    "size": 540015,
    "type": "xlsx"
  }
}
```

`task_no` 是从文件名末段提取出来的任务号（按 `separator` 切分并去掉扩展名），`created` / `modified` 是本地时间字符串。**典型用法**：watchdog 定时 GET 这个接口，把 `task_no + created + modified` 和上一次结果对比，任一变化就说明有新文件生成，可以触发后续节点（例如通知 MES）。同一任务重跑时 `task_no` 不变但时间会变，所以三个值一起对比才稳妥。

`type` 可省略；省略时在所有允许的扩展名里找最新的。没有可下载文件时返回 404。

### 读报告头部信息

```bash
curl "http://127.0.0.1:18981/get_info/A03A35D26110605S2?type=txt"
```

```json
{
  "ok": true,
  "file": "20261106_150917_A03A35D26110605S2.txt",
  "info": {
    "lotNo": "A03A35D26110605S2",
    "equipment": "CNSH",
    "thickness": 13,
    "length": 15515.0,
    "totalDefects": 33350,
    "typeCounts": { "1": 156, "2": 399, "3": 2564 },
    "defectType": { "1": "针孔", "2": "压坑", "3": "折皱" },
    "thresholdTop": { "brightThreshold": 20, "originalThreshold": 18 }
  }
}
```

只返回报告头部摘要，不返回缺陷明细。`task_no` 的匹配规则和下载接口一致（全名或末段精确匹配）。`info` 里的字段名和二级结构完全由 `[report.fields]` 配置决定：未配置的字段不出现，类型按 `type` 转换，`int` 遇到小数会报错，`float` 会自动剥掉 `[m]`、`[mm]` 这类单位。多个文件同时命中时返回 409 并列出候选，用 `?type=` 指定类型即可。

### PowerShell 写法

```powershell
Invoke-RestMethod -Uri http://127.0.0.1:18981/api/config/update -Method Post `
  -ContentType 'application/json' -Body '{"name":"Thickness","value":"25"}'

Invoke-WebRequest -Uri http://127.0.0.1:18981/download/AS9283331.xlsx -OutFile AS9283331.xlsx
```

### 接口文档（Swagger UI）

浏览器打开 `http://127.0.0.1:18981/docs/`，可以看到全部七个接口的请求体、参数和响应说明，也能在页面上直接发起请求。地址末尾的 `/` 不要省。

机器可读的 OpenAPI JSON 在 `http://127.0.0.1:18981/openapi.json`。

页面静态资源已打包进程序，内网机器不需要访问外网 CDN。如果 `download.enabled = false`，文档里仍会列出下载接口，但实际并未注册，以配置为准。

### 错误码

| 状态码 | 含义 |
|---|---|
| 400 | 参数不合法：字段不在白名单、值为空或含换行、`type` 不在允许列表 |
| 404 | 下载没找到匹配文件、没有可下载文件、接口未启用 |
| 409 | 匹配到多个文件，用 `?type=` 指定类型或按返回的候选全名重试 |
| 500 | 读写文件失败、目录不可访问、报告头部解析失败（如类型配置错误或文件损坏） |

## 打包与分发

### 打包

```bash
cargo build --release
```

产物在 `target/release/config-api`（Windows 为 `target\release\config-api.exe`）。**不要用 `cargo run` 生成的 debug 版本分发**。

把下面这些打成一个 zip 即可：

```text
config-api-1.1.0-windows-x64/
├── config-api.exe
├── config.toml
├── data/SmartViewConfig.txt
├── data/downloads/
└── README.md
```

Swagger UI 的静态资源已经编进 exe，不用额外打包网页文件，目标机器也不需要访问外网 CDN。

### 目标机器上的步骤

1. 解压到任意目录（建议固定路径，方便写服务脚本）
2. 按实际情况改 `config.toml`
3. 把要改写的 txt 放到 `files.base_dir`，把要下载的文件放到 `download.roots`
4. 双击 exe 或命令行启动
5. 从另一台机器访问 `http://内网IP:18981/api/config` 验证

### 局域网访问

只在本机用：`host = "127.0.0.1"`，什么都不用改。

局域网其他机器要用：把 `host` 改成**本机的内网 IP**（例如 `192.168.1.10`），并在 Windows 防火墙放行 `18981` 端口：

```powershell
New-NetFirewallRule -DisplayName "config-api-18981" `
  -Direction Inbound -Protocol TCP -LocalPort 18981 `
  -RemoteAddress 192.168.1.0/24 -Action Allow
```

按实际网段和端口改。**部署完从外网或另一网段访问一次，确认端口不可达**——本方案不做登录鉴权，安全边界就是网络隔离。

### 跨平台注意

- macOS 版本只能在 macOS 上编译
- Linux 静态版（musl）不依赖目标机器的 glibc，适合麒麟、统信、openEuler
- Windows MSVC 版依赖 VC++ 运行库；裸机可用静态 CRT 版或安装 VC++ Redistributable
- 未签名的 exe 可能被杀毒软件误报，企业内部分发建议做代码签名

## 常见问题

| 现象 | 原因与解决 |
|---|---|
| 启动就退出，提示 `base_dir` 不存在 | 路径写错，或 Windows 反斜杠没双写 |
| 提示 `download.roots` 不存在 | 下载目录没建；按配置里的路径建好目录 |
| `Address already in use` | 端口被占用，改 `server.port` 或结束旧进程 |
| 局域网访问不到 | 检查 `host` 是否写成内网 IP、防火墙是否放行 |
| 下载返回 404 | 检查类型是否在 `extensions` 里、文件名末段是否匹配 |
| 下载返回 409 | 候选不唯一；用响应里列出的完整文件名重试 |
| `/api/download/latest` 404 | 检查 `[download.latest].enabled`、目录里是否有允许类型的文件 |
| `/get_info/...` 404 | 检查 `[report].enabled`、`report.extensions`、文件名末段是否匹配 |
| `/get_info/...` 500 提示不是合法整数 | `type = "int"` 的字段读到了小数或空值；把该字段改成 `float` 或检查报告格式 |
| `/get_info/...` 返回字段不全 | 白名单语义：没写进 `[report.fields]` 的字段不输出 |
| `/get_info/...` 提示编码错误 | 检查 `report.encoding` 是否和实际文件一致（样例 txt 是 `gbk`） |
| 写文件报 `os error 32` | 文件被记事本或同步盘占用，关掉占用程序 |
| 中文乱码 | 被改写的目标文件是 GBK；另存为 UTF-8。报告 txt 则设置 `report.encoding = "gbk"` |
| 浏览器提示 CORS | 把前端页面地址写进 `[cors].allowed_origins` |
| 打开 `/docs/` 是 404 | 地址末尾必须带 `/`；确认用的是包含 Swagger UI 的新版本程序 |

## 文档索引

- 本文：面向使用者的运行、配置、接口与打包说明
- [`docs/Windows打包分发速查.md`](docs/Windows打包分发速查.md)：拷贝到另一台 Windows 运行的最短清单与踩坑记录
- [`docs/Axum配置接口_完整实现与打包指南.md`](docs/Axum配置接口_完整实现与打包指南.md)：面向开发者，逐模块代码说明与打包矩阵
- [`docs/Axum配置接口_手把手教程.md`](docs/Axum配置接口_手把手教程.md)：面向学习者，从 Hello World 一步步推导到最终版本

## 许可证

基于 [MIT 协议](LICENSE) 发布。Copyright (c) 2026 jasonbu163
