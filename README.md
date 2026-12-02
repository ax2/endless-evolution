# 无尽演化 · Endless Evolution

一个由 Rust 内核持续运行的自动演化沙盒。主世界从一个抽象细胞开始。在同一条时间线上，活细胞分化为有供给核心和外壳的个体。风暴改变可用功并磨损外壳，修复和出芽竞争真实的资源。聚落加工原料，用部件造出工坊、发射设施和中继站，之后才能发展出自主航行和交流。

蓝图与部件沿同一航线分别传播。当地聚落发出的需求必须先抵达对方，对方才会备货或回传蓝图。蓝图抵达后，聚落必须完成两次试制，才能降低后续制造耗功。部件在交割前属于在途库存，仓库满时会暂存在货场。进入「地表观测」可查看各天体的环境、个体器官和生产链。点击大事记中的时间可以查看当时已提交的快照，实时世界仍会继续运行。

工坊设备会随时间和风暴磨损。检修消耗备件和可用功，留下能耗功回收的废料。停机会暂停自动试制、建设、勘测、发射和新调度，仍可手工制作维修部件。在途货物和信号继续抵达。新规则在继续运行旧生物圈时写入一条明确的迁移提交，迁移前后的状态都能重放。航线图按提交状态显示迁徙、货运和信号，节点颜色和地表仪表显示设备停机状态。

建有中继站的聚落能自主运行维修互助协定。连续缺件会触发有航程延迟的求助。请求抵达后，邻居按申请时间、本地储备、设备状态和可用功审理。每次放行会支付审批和运输能耗，至少保留三份本地部件。批准信号先到，货物按完整航程进入应急货场，实际检修时才会消耗。停机的聚落仍可通过应急信号收发请求和接收部件。「聚落互助」显示申请、运输、库存和实际使用量。拒绝理由和实际修复同时记入回放与小说史料。

这个版本覆盖了从早期生态到多细胞、聚落工业和星际交流的一条连续过程。器官、遗传、社会与航行使用有限的抽象规则。复杂行为、文化制度、跨载体生命和递归星际组织继续沿 V4 设计开发。既有四个场景及其存档可从「场景实验」入口打开。

## 科学观测

「天体观测台」从已提交的世界读取演化步数和已发现天体。虚构天体的轨道参数由世界种子生成，双体模型给出周期、轨道位置及当前距离。入射辐照度按距离平方反比估算，全球吸收按球面投影及球面反照率计算。辐射平衡温度适用于均匀再分布、发射率为 1 的模型，忽略了温室效应、内部热源和热惯性。1 步对应 2 个观测台模型日。该比例用于播放轨道，原有的生态步、航程和游戏量子仍按存档的规则计算。

地球参照采用名义太阳通量 1361 W/m²、0.294 的球面反照率和 0.0167 的轨道偏心率。它是便于核对量级的模型基准。NASA TSIS-1 的 2019 年太阳活动极小期测值约为 1361.6 ± 0.3 W/m²。[IAU 2015 B3](https://www.iau.org/static/resolutions/IAU2015_English.pdf#page=7) · [NASA 地球参数](https://nssdc.gsfc.nasa.gov/planetary/factsheet/earthfact.html) · [NASA 地球能量收支](https://science.nasa.gov/earth/earth-observatory/climate-and-earths-energy-budget/) · [NASA TSIS-1](https://earth.gsfc.nasa.gov/climate/projects/solar-irradiance/science) · [NIST CODATA](https://physics.nist.gov/cuu/pdf/wallet_2022.pdf)

地球球面纹理来自 NASA Earth Observatory 的 Blue Marble Next Generation 2004 年 8 月全球地表合成影像。项目内版本从原始 5400 × 2700 JPEG 缩小至 1440 × 720。球面光照由模型计算。其他天体使用生成纹理。[NASA 影像来源](https://science.nasa.gov/earth/earth-observatory/blue-marble-next-generation/base-map/#august) · [原始 JPEG](https://assets.science.nasa.gov/content/dam/science/esd/eo/images/bmng/bmng-base/august/world.200408.3x5400x2700.jpg)

「提交记录与守恒」列出未经物理单位换算的真实游戏账本。实况曲线每 4 步记录一次本次运行中的已提交状态，至多留 96 个采样点，并标注当前快照。选择历史大事记时显示对应快照读数。虚线仅连接实际样本。

## Windows 启动

从 [GitHub Releases](https://github.com/ax2/endless-evolution/releases) 下载 `endless-evolution.exe`，放到自己可写的目录后双击。程序会启动本机服务并打开游戏页面。若浏览器没有自动打开，打开启动窗口显示的 `http://127.0.0.1:端口/`。游玩时保留启动窗口。

演化随程序启动自动开始，关闭观察页面后仍然推进。关闭程序会停在最后一次提交，重新打开会续接。新世界保存在 `saves/biosphere.db`，上一版的 `saves/evolution.db` 仍可用原规则查询、推进和回放。双击启动时，`saves/` 位于程序旁边。从仓库的 `target/debug` 或 `target/release` 启动时，使用仓库根目录的 `saves/`。也可运行 `endless-evolution.exe play [保存目录] [端口]` 指定路径。

## 自动模型研究

主世界自动查找正在本机运行的 [Ollama](https://docs.ollama.com/) 模型。设置 `EE_OLLAMA_MODEL` 固定模型名，设置 `EE_OLLAMA_PORT` 修改默认端口 11434。对 [llama.cpp](https://github.com/ggml-org/llama.cpp/tree/master/tools/server)，设置 `EE_LLAMA_PORT` 指向本机推理服务，可用 `EE_LLAMA_MODEL` 固定模型名。例如，在本机推理服务已启动后，从同一 PowerShell 窗口运行：

```powershell
$env:EE_LLAMA_PORT = '8080'
.\endless-evolution.exe play
```

模型后台读取已提交的环境、发育和谱系状态，提出一处虚构遗传性状变化。Rust 校验响应，在等量资源与相同季节条件下比较亲本和候选的繁殖、协作和发育，再让通过的候选等待一次有预算的复制。候选有有效期，实际使用的子代会记录响应哈希。等模型回复或服务不可用时，世界照常运行并显示连接状态。设置 `EE_NO_MODEL=1` 可运行纯自然规则对照。模型服务和权重独立提供。

也可从具有新 `OPENAI_API_KEY` 的本机环境启动程序。设置 `EE_OPENAI_GAME=1` 后，主世界改用 OpenAI Responses API，默认模型为 `gpt-6-luna`。游戏研究的请求至少相隔两分钟，每次最多 1024 个输出 token。可用 `EE_GAME_MODEL` 覆盖默认值。API 凭据只从启动进程的环境读取。模型只收到完成任务所需的模拟数据。

## 小说 · 潮源纪

从主界面的「小说 · 潮源纪」进入。随附序章《潮线以下》可直接阅读。连接 OpenAI 后，默认用 `gpt-6.2-sol` 撰写新章，可用 `EE_NOVEL_MODEL` 覆盖。每章至少 2400 个汉字，单次最多 9000 个输出 token。新章会沿用全书写作准则、前序连续性和当时的世界设定，正文、取材步号、模型和区间的提交指纹保存在独立的 `saves/novel.db`。

手动写作选取已提交的起止步，两端均包含，每章最多覆盖 4096 步。定期连载默认关闭，启用后每隔 15–1440 分钟检查一次新提交，默认间隔 20 分钟。积累超过 4096 步时，连载从待写的最早区间分章覆盖。生成成功后才会推进取材范围，失败时可保存设置恢复同一段。两种写作方式都需要模型额度，关闭游戏后不会在后台继续调用。模型不可用时仍可查看档案与当前设定。

要重放历史，可执行 `endless-evolution.exe saves/biosphere.db replay`。运行 `endless-evolution.exe saves/biosphere.db event 42` 可以查询第 42 步的谱系事件、模型响应及提交哈希，前提是该步已经提交。用 `init biosphere` 可初始化一个新规则存档，用 `init evolution` 可创建上一版规则的存档。

## 第四章 · 回响工坊

运行 `endless-evolution.exe play`，进入「回响工坊」。在 13 个工班内交付一台样机，使其用机载电量完成两站巡检。

先挑选脉冲式或缓冲式。两个台架分别比较基线与方案的误差，证据达标后才能标定工艺。仓站发料两班后到货，工位还要经过预留、装配、质检。取消预留会退回材料；已消耗的试验样本和功仍在记录中。脉冲式节约板材，缓冲式每站耗功更少。样机离站后只使用机载电量，读数会记入生产记录。

本章以预设工坊和机械样机验证 I5 科研、制造与有限独立运行。试验是游戏内的确定性台架场景。样机的验收范围是两站巡检。本章独立自动保存到 `saves/workshop-N.db`，既有章节和实验分支可继续使用。

## 第三章 · 渡口议事

运行 `endless-evolution.exe play`，打开程序显示的地址并进入「渡口议事」。六日内要让两村无缺餐、河村完成护田实践，并让公共救济的 2 粮实际到账。

第 3 天涨水。山村有护田经验，派信使需要口粮，经验次日送达。河村收到后自主安排一天实践，从下一天起可以在涨水时继续收成。议事会只收到已送达的河村库存报告，救济协定需两村代表同意，批准后山村拨粮入公共粮仓。符合协定的救济粮和山村直接赠粮都先出库，次日抵达才进入河村库存。表决拒绝、实践、收成、在途和到账均可在交割账中查证。

本章采用明确的双聚落初态和本地规则，验证 I4 的知识传播、决策与实物分配。每回合自动保存至独立的 `saves/commons-N.db`。两章旧存档和既有实验分支可继续使用。

## 演化实验台

运行 `endless-evolution.exe play`，打开任一章节，推进主线后切换到「实验台」。

- **双湾复苏**可从第 1 回合结束开两条分支。第 2 回合分别保持观察和关闭通道，推进到第 4 回合，比较两湾种群、东湾库存、首次迁移与累计转移物料。快照有栖地、种群和细胞三种尺度。
- **潮线之躯**可从第 2 回合结束分岔，比较迁往背潮湾与留在浅滩受损后修复。对照表显示分岔后的累计耗功、外壳损伤、修复成本与子代首次独立发育回合。快照有栖地、个体和组织三种尺度。

「同回合对照」使用同一章节、同一主线存档和相同起点哈希。点击带下划线的数值即可打开对应快照与事件。分支使用独立的 `saves/lab-N.db` 保存原始事件前缀、起点哈希及后续提交。两章主线存档和上一版的《潮线之躯》实验分支都可直接续玩。

## 第二章 · 潮线之躯

启动方式与第一章相同。打开本机界面后点击「潮线之躯」，或访问 [第二章本机地址](http://127.0.0.1:7878/body)。

六回合内维持亲体的供给索和外壳，并让离体芽体自行摄取、维护和形成供给索。摄取核心消耗栖地的底物与可用功，供给索从核心向外周输送储备，外壳支持运动与繁殖。第三回合的退潮会损坏浅滩外壳。迁至背潮湾消耗 2 功，留在浅滩则可用外周储备修复。芽体随谱系事件继承亲体的摄取与供给参数，释放当回合尚未完成独立维护。

本章从 I2 的显式原型亲体开始。该初态是可复现的设计场景。每回合的摄取、发育、移动、损伤、修复和离体均有物料与功预算，事件与快照在同一事务保存。身体年鉴支持追溯和回放。两章分别使用 `body-N.db` 和 `bay-N.db`，第一章旧存档可直接继续。

## 试玩双湾复苏

从 [GitHub Releases](https://github.com/ax2/endless-evolution/releases) 下载 Windows 可执行文件，在希望保存进度的目录运行：

```powershell
.\endless-evolution.exe play
```

打开程序显示的地址，进入「场景实验」中的 [双湾复苏](http://127.0.0.1:7878/bay)。Linux 或 macOS 可运行 `cargo run --locked --release -- play`。运行时界面和 Rust 模拟都随程序提供。

四回合后结算。西湾、东湾各需至少两个细胞，东湾需留下至少四个底物量子。查看局部库存，比较自然演化和拟议干预的下一回合结果，再确认推进。你有两点干预额度，可暂时关闭通道，或为一个区域隔热一回合。年鉴记录每步出生、迁移和干预，支持校验回放。

游戏每回合自动保存到运行目录下的 `saves/bay-N.db`。刷新或再次运行命令会打开最近一局。新开一局会保留上一局的独立存档。可用 `play 保存目录 端口` 指定路径和本机端口。此客户端用于首玩验收，正式 Godot 工作台沿设计路线继续开发。

## 观察跨区迁移

```powershell
$ee = './target/debug/endless-evolution.exe'
$save = './target/regions.db'
& $ee $save init regions 6
& $ee $save step
& $ee $save step
& $ee $save event 2
& $ee $save step
& $ee $save replay
```

西区与东区通过一条双向通道相连，各自从 16 个底物量子和 12 个可用功量子开始，创始细胞位于西区。每步先在各区结算同化与复制，再结算迁移。区域在步首累积到 4 个热量子时，当步每个细胞的吸收上限下调 1。热量留在产热区。

当一侧更热、热量达到 4、底物比另一侧更少且还有可用功时，通道本步允许一个已有细胞迁移。细胞携带体物质、储备和原有遗传参数，出发区支付 1 个功量子并将其记为热。迁入细胞从下一步开始参与当地反应。种子 `6` 的第二步会记录细胞 2 从西区向东区转移 6 个物料量子。事件同时记录各区反应、出生、吸收限制和迁移，供保存和回放。

既有 `init` 和 `init ecology` 存档可以用原来的规则继续查询、推进和回放。新建多区域存档使用 `init regions`。

## 推进一个生态池

用下文的构建命令生成程序，再用独立存档运行：

```powershell
$ee = './target/debug/endless-evolution.exe'
$save = './target/ecology.db'
& $ee $save init ecology 2
& $ee $save step
& $ee $save event 1
& $ee $save step
& $ee $save query
& $ee $save replay
```

生态池从 32 个底物量子、24 个可用功量子和一个吸收率为 2 的抽象细胞开始。每次同化消耗 2 个底物量子和 1 个可用功量子，产出 1 个储备和 1 个热量。多个细胞按需求比例共享底物和功，整数余数相同时按步轮换优先顺序。随后每个具备 2 个储备的亲本可花费 1 个可用功完成一次复制，两个储备组成一个子代的体物质。可用功转为环境热。

只有获得复制预算的亲本才抽样。游戏设定单次复制的变异概率为 1/4。抽样地址由种子、步和亲本 ID 确定，发生变异时子代的吸收率沿 1–4 循环前进一档。出生事件记录抽样值、亲子 ID 和两者的遗传内容哈希。`replay` 应用已记录的出生结果和资源差量。已有 I0 存档可继续查询、推进和回放，模型候选与玩家授权编辑仍在 I0 实验中运行。

## 跑一次对照实验

需要 Rust 1.99.1 和 C 编译器。Windows 使用 Visual Studio C++ Build Tools 与 Windows SDK。以下为 PowerShell 命令；脚本将 Cargo 下载、临时文件和构建产物放在项目的 `target/` 中。工具链未加入 PATH 时，可将 `EE_RUST_BIN` 指向已有工具链的 bin 目录。

```powershell
./scripts/cargo-local.ps1 build --locked
$ee = './target/debug/endless-evolution.exe'
$save = './target/pool.db'
& $ee $save init
$a = & $ee $save propose fixed | ConvertFrom-Json
& $ee $save candidate $a.candidate
& $ee $save query
& $ee $save admit $a.candidate --authorize
& $ee $save step
& $ee $save event 1
& $ee $save replay
```

Linux 和 macOS 可用 `cargo build --locked`，随后运行 `./target/debug/endless-evolution`。每个新世界使用一个新存档路径。再次打开已有存档时从 `query` 开始。

初态有 12 个抽象物料量子，继承参数 `uptake_rate` 为 1。固定响应建议改为 3。隔离实验各运行两个 tick，对照组吸收 2 个量子，实验组吸收 6 个。此时主世界库存仍为 12。玩家授权消耗 2 个量子并记录亲本、子代内容哈希及提案来源。再推进一 tick，库存为 7，生物量为 3，工程支出为 2。重复采纳返回同一个提交版本。

## 模型和录带

| 命令 | 输入与证据 |
|---|---|
| `propose fixed` | 可重复的本地固定响应，执行模式为 `offline_fixture` |
| `propose live MODEL` | 向本机 Ollama 的 `/api/chat` 请求结构化候选；MODEL 使用已安装的模型名。默认端口 11434，可通过 `EE_OLLAMA_PORT` 设置 |
| `tape REQUEST` | 导出原始 UTF-8 回复、SHA-256、来源和输入摘要 |
| `propose recorded FILE` | 在匹配的初态、规则和提示上重新处理录带，保留原始来源 |
| `audit REQUEST` | 查看模式、请求终态、尝试编号、耗时、可用的 token 计数及候选处理结果 |
| `replay` | 从创世状态应用已提交差量，核对各步哈希及存档当前状态，无须模型服务 |

本地模型服务独立运行。它收到的任务限于抽象参数编辑，网关绑定世界、分支、来源、权限和预算。超时最多重试一次，两次尝试共用请求 ID。查询、推进和事实回放可以在独立进程中继续。录带示例适用于 PowerShell 7，在推进或采纳前运行：

```powershell
& $ee $save tape $a.request_id | Set-Content -Encoding utf8NoBOM ./target/input.json
& $ee $save propose recorded ./target/input.json
```

适配器使用 Ollama 的结构化输出、非流式回复与 token 计数字段。[Ollama Chat API](https://docs.ollama.com/api/chat)

## 验证和存储

```powershell
./scripts/cargo-local.ps1 test --locked
```

Rust 集成测试执行这条纵切，并用 16 个 AI 契约夹具核对接受条件和拒绝码，覆盖过期、超预算、越权、写入失败回滚和并发重复采纳。HTTP 测试使用回环测试服务器。真实模型推理待在配置了 Ollama 模型的环境验收。

SQLite 在同一事务中写入资源与谱系差量、适用的回执和快照。存档中的物料数量用规范十进制字符串表示。查询以只读方式打开数据库。构建指纹覆盖编译器、目标、构建配置、锁文件、源码与提案 Schema。当前运行时每个存档只含一条时间线。多区域环境反馈、多分支重新模拟、图形客户端及高级域仍在开发路线中。

## 设计与后续开发

[Rust 公共类型](design/contracts/core_contract.rs) · [候选信封 Schema](design/specs/llm_proposal.schema.json) · [AI 契约夹具](design/fixtures/cases)

I1 在 I0 上建立生命与生态，I2 接入身体与发育。I3 工作台可从 I0 开始，I4–I6 可使用来源明确的高级初态并行验证，I7 持续做跨域集成。

[MIT 许可证](LICENSE)
