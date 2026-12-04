# Loom GitHub Actions 优化计划书

日期：2026-12-04（Asia/Shanghai）｜核对基线：`main` / `ac5f06a67441976018506164b1e0adca7b6b591b`｜下列阶段为原计划，当前批次以第 0 节为准

## 0. 整批实施与远端迁移

按用户评审结论，候选范围、Rust 全量编译去重、CodeQL 语言选择、OSV 同 job、候选冒烟分级、候选原生最小传输、Release probe、候选 profile、静态 PowerShell 契约及 Docker 下载/层缓存统一改完，再统一验证。CodeQL 的已选语言仍进行全量查询；无法可靠判定时全扫。依赖契约合进现有 `osv-scan`，保持锁清单、报告校验、正式发布硬阻断及 job 名。

**远端迁移顺序**：常规情况下，先让 PR 产生可核验的 `CodeQL gate summary`、`Scan committed dependency locks` 和 `CI gate summary`，再保留 strict 和现有集成绑定，将三项旧 `Analyze …` 及 `policy-contract` 替换为 `CodeQL gate summary`。本次用户另行批准不等 hosted 结果，允许在规则迁移时只为当前合并者开临时 PR bypass，按已核对的 PR head 合入后立即撤回，不关闭规则集、不强推 `main`。合入后保留 `main` 全扫与 PR 分级，检查迁移后的上下文；hosted 构建和耗时未验不得记为通过。回滚须协调旧工作流和规则集上下文，不能只回滚 YAML。

并发冒烟、sccache、原生二进制和 `node_modules` 直用缓存、按测试名裁剪 Windows 全量以及继续收窄未知脚本门禁依旧需要独立的实测或资源隔离证据；不把这些假设强制变成默认配置。正式发版继续七项串行冒烟。

## 1. 决策摘要

**先减少普通 PR 和主干的重复重型作业，再消除同一 Windows 作业内的重复编译。发布和安全验证不靠减少覆盖换速度。**

本计划综合用户提供的 `OPT-01` 至 `OPT-10` 与 Loom 的运行日志、工作流、仓库规则和测试契约。建议拆成可独立回退的 PR，不按原稿把路径过滤、分支必过检查、三类缓存和发布改造一起上线。

| 场景 | 优化后的预期行为 |
| --- | --- |
| 日常 PR | `CI gate summary`、三类 CodeQL、两项依赖安全检查保持必过；按变化分级运行测试，不为无关改动构建 Windows 候选包。 |
| 合入 `main` | 用实际合入范围判断候选是否有价值；不因 PR 已出过候选就自动跳过合入后验证。Windows 全量验证仍按现有规则执行。 |
| Windows 候选包 | 仍验完整性、干净源码与核心冒烟；后续允许对扩展冒烟分级，手动可以跑全套。候选包不是发布授权。 |
| 发版预检 / Tag 发布 | 同提交 OSV、原生重建、正式编译配置、七项冒烟、对应源码、完整性复验及发布证明不变。预检不发布；候选产物不晋升为正式产物。 |

## 2. 实测基线与证据缺口

| `V0.3.1` 相关样本 | 整条流程 | Windows 开跑前累计等待¹ | Windows 作业运行 | 主要步骤 |
| --- | ---: | ---: | ---: | --- |
| [PR #137 CI](https://github.com/aiaimimi0920/Loom/actions/runs/47323604197) | 41:45 | 19:58 | 17:15 | workspace 全测步骤（含 doctest）9:42；Rust 缓存完整命中 |
| [PR #137 候选](https://github.com/aiaimimi0920/Loom/actions/runs/47323604163) | 约 42:00 | 21:43 | 19:32 | 构建和打包 10:07；验包和冒烟 6:20 |
| [主干 CI](https://github.com/aiaimimi0920/Loom/actions/runs/47329986635) | 90:48 | 57:26 | 33:15 | root / Tauri / runtime host 三段 `cargo check` 共约 13:51；Rust 缓存未命中 |
| [主干候选](https://github.com/aiaimimi0920/Loom/actions/runs/47329986722) | 75:03 | 42:53 | 32:04 | 构建和打包 17:33；验包和冒烟 9:03；Rust 缓存未命中 |
| [无标签发布预检](https://github.com/aiaimimi0920/Loom/actions/runs/47329990814) | 88:41 | 61:38 | 27:02 | 首个 job 第 36:55 才开跑；Rust 缓存未命中 |
| [`V0.3.1` 正式发布](https://github.com/aiaimimi0920/Loom/actions/runs/47344158091) | 18:02 | 3:09 | 14:12 | 构建和打包 4:51；验包和冒烟 5:53；Rust 缓存完整命中 |

¹ 从本次工作流开始计到 Windows job 开始，可能含声明依赖的执行、job 调度及队列时间，不全是 Windows runner 排队。不要把并行 job 的时长相加当作关键路径，也不要把 `cargo nextest` 步骤全部算作执行测试的时间。

- **已证实**：普通 PR 的约 40 分钟不是纯编译时间；同一批代码的不同运行有明显冷热差异。那次主干 push 同时触发六条工作流；随后还有手动预检。缓存 API 返回 22 项、`10666815261` bytes（9.93 GiB），只代表当时的存量。
- **尚未证实**：实际账户并发上限、队列是否严格 FIFO、每一步等待的具体原因、缓存未命中的原因，以及 Defender、nextest 分组、链接或打包各自造成的开销。原稿的固定「20 槽」「单次省 20–28 分钟」「日常总耗时 8–12 分钟」不作为承诺。Linux 与 Windows 测试只比较相同 commit、测试清单、build/run 分段和冷热条件。

## 3. 不可降级的约束

- **主干必过检查**：已实查 ruleset `28733920`，开启 strict，当前要求 `CI gate summary`、`Analyze javascript-typescript`、`Analyze rust`、`Analyze actions`、`policy-contract`、`Scan committed dependency locks`。常规提速不改变这些名字、上下文或含义；禁止用无条件成功的占位 job 替换。Windows 候选包不是这个 ruleset 的必过项。
- **代码与依赖扫描**：三类 CodeQL 的全量分析与 SARIF 类别先保持不变；OSV 保持现有锁文件清单、失败语义、JSON/SARIF 校验与上传。发布扫描必须与实际打包的不可变 SHA 一致，并强制阻断发现；Docker 保持 Trivy 扫描与失败阻断。
- **正式发布**：`libaria2` 继续用固定工具链现场重建并验证；保留对应源码和许可材料。正式包不可跳过 `npm ci`，不可加 `node_modules` 直用缓存、候选编译 profile 或候选原生缓存。现有 npm 下载缓存和独立 Rust 发布缓存与「必须运行 `npm ci`」不矛盾。发布凭据、证明和 `contents: write` 留在独立发布 job。
- **工作流信任边界**：外部 Action 固定完整 SHA；checkout 不持久化凭据；不引入 `pull_request_target`、PR 可写的可信发布缓存、跨 run 复用 PR 产物，或为原生复用工作流恢复动态 checkout ref。缓存缺失不应绕过验证。

## 4. 十项建议的取舍

| 原编号 | 决策 / 阶段 | 执行规格 |
| --- | --- | --- |
| `OPT-01` 候选与边界诊断触发 | **首批实施 · A1** | 用同一套候选专用范围判断 PR 和 `main`；普通改动跑 CI，发布链、原生组件、依赖/打包配置和明确的运行时边界才自动出候选。保留手动全跑；如扩大跳过面，先建立定期全套兜底。`Plugin Boundary Diagnostics` 覆盖 PS 5.1、TLS、限额、清理及失败证据，不是候选冒烟的完全副本；经契约确认后只解除对候选 YAML 的无关联动，保留其真实输入路径。 |
| `OPT-02` 依赖安全跨 VM | **可做 · A3，独立 PR** | 先验证 `policy-contract` 在 Ubuntu `pwsh` 的路径、子进程和失败行为，再迁移 runner；保留两个 job/context、`osv-scan` ID 和 `needs`。**迁 Ubuntu 不会减少 job 跳数**，只能少占 Windows runner；实测不改善或不兼容就回退。不直接并入 OSV：本地契约没锁 job 名，并不代表远端 ruleset 没锁。 |
| `OPT-03` CodeQL diff / 按语言跳过 | **按语言跳过不采纳；diff 研究 · D** | 保留 PR 三语言全量 `security-extended` 和类别。`CODEQL_ACTION_DIFF_INFORMED_QUERIES` 是 diff-informed 分析，不等价于只提取变动文件，更不能把省掉整个 Rust job 的时间算成收益。若未来试点，必须用固定 Action 版本核验 SARIF、未变路径发现和 required checks；若与全量 PR 安全契约不等价，不上线。 |
| `OPT-04` CI 重复编译、分级、进程开销 | **编译去重首批 · A2；其余 B** | 首先核对 root / Tauri / 独立 runtime host 的 Cargo target 与 nextest 清单。用明确 `--all-targets` 或补缺口的定向 `check` 保持目标覆盖；保留原有 doctest、MCP ignored 用例、现有格式门、失败复测和 `slim` 生产目标检查。暂不因「Linux 更快」按测试名字跳过 Windows 套件。后续只细分可证明无关的 `scripts/` 路径；PowerShell 批处理需证明隔离、错误传播和任一子任务失败时立即阻断；nextest 并发单独测。 |
| `OPT-05` 冒烟分层与并行 | **候选分层 · B；并发 · D** | 现有 `-RunSmoke` 有四项（standalone、Otter canvas、Otter error preview、plugin boundary），不是三项；其中 plugin boundary 仍需 `bridge_probe`。`-RunOptionalPluginSmoke` 增加 framework art-store、Surface、authored Art 三项。候选只对可证明无关的变更跳过扩展夹具，相关或未知变更、手动全套、正式发布继续七项。并发不得与分层同 PR；隔离验证前保持串行。 |
| `OPT-06` 缓存原生构建 | **不先缓存 · B；候选缓存只做后备实验 · C** | 优先给共享原生 workflow 加默认完整的交付范围：候选在确认消费契约后只传 `loom_aria2.dll`、`COPYING`、`build-receipt.json` 和必要验证证据，仍现场重建和验证；正式继续带齐源码及工具链材料。若还值得缓存，限候选、按完整输入严格命中且重新验证二进制、许可和 receipt；不能只检查文件存在。 |
| `OPT-07` ThinLTO 与 `bridge_probe` | **分两项试验 · B** | 优先试显式传入本次构建的 Release probe 绝对路径；从实际调用者传递，不在 `NativeBridgeProbe.ps1` 加「优先找到现成 Release exe」的隐式回退。核对 profile、feature、`target` 与产物来源，不预设命中 Cargo。候选 ThinLTO 单独冷/热 A/B，并按新 profile 更新候选缓存键；比较构建时间、包体和运行验收，不能仅因移除覆盖就宣传一定更快。正式发行 profile 不动。 |
| `OPT-08` sccache | **有数据再做 · C** | 先量现有 `Swatinem/rust-cache` 命中与重复编译。只有确认相同 Rust 编译单元重复、且明显值得时才在一个非发布 job 试点固定 SHA 的 sccache，衡量可缓存比例、`RUSTC_WRAPPER` 网络开销、保存体积和回退。不得从 PR 写可信缓存，避免双缓存放大占用。不进发布链。 |
| `OPT-09` Docker Buildx | **单独试点 · C** | 优先验证 Buildx 层缓存是否对 Docker 自身显著有益；使用明确 scope，审查默认分支/PR 的读写及 TTL、限流、配额和 OS 基础层刷新。`type=gha` 默认不会跨 GitHub runner 持久化 `RUN --mount=type=cache` 的内容；必须实测有源码改动时的命中，再考虑可验证的依赖层。不为 `8–12` 分钟 PR 目标把 Docker 的独立收益算入必过关键路径。 |
| `OPT-10` npm 与桌面依赖 | **低优先 · C** | 已有 npm 下载缓存和部分 Neuro UI 缓存。先测约几十秒的 npm 安装是否值得增加复杂度；优先下载缓存，不默认缓存可执行 npm prefix 或完整 `node_modules`。桌面端若需试验，限定非发布且用现有依赖 receipt 校验本地 UI 构件、锁、Node/npm 与平台，不用仅两份 lockfile 的 key。 |

## 5. 实施顺序与验收卡

### A0 — 建立基线（只读取数）

- 从 Actions API 保存 commit、event、workflow、run attempt、job/step 时刻、结论、Windows runner 数、缓存命中与保存耗时。按 `普通 slim PR`、`full PR`、`main`、`候选`、`无标签预检`、`既有正式发布` 分组，不将不同组的分钟数横比。
- 分清三个指标：**提交到必过项全部完成**的墙钟；**Windows job 实际时长**；**编译、测试、签名/证明等关键步骤的净时长**。候选和 Docker 单独报。把 job 依赖完成到 runner 开跑的时间单列为调度等待估计。
- 每个比较组尽量收集冷/热各至少 3 个可比成功样本，失败、超时、取消和重跑单列。样本少时只列原值与中位数；有足够样本再报 p90。若无法在不清缓存的前提下取得可比冷样本，明确记为缺证，不删除现有缓存、不伪造结果。

### A1 — 减少无意义打包（第一个实现 PR）

- 在候选工程规则中区分「执行候选」「执行扩展冒烟」，先只改变候选触发。范围覆盖发布与原生脚本、工作流/Composite Action、lockfile/manifest、协议和受防护的插件/进程输入。颗粒度与目录归属要有测试，不直接把当前 PR `paths` 照抄到 `main`。
- 优先用完整 diff、单一规则源，异常或不可判定时全跑。若保留/采用 GitHub 外层 `paths`，明示文件列表限制和绕过兜底，不能让外层过滤提前吞掉敏感文件。覆盖 rename 的旧/新路径、删除、首次 push/无效 `before`、大 diff、多提交合并和 `workflow_dispatch`。权衡是否保留 `change-scope` 小 job：它能避免重机开跑，但本身也要排队。
- **过线**：普通文档/不相关 UI 改动不启动候选 Windows job；代表性打包、锁、原生和边界变更确实启动；手动全套可用；六个必过项不变。对于 PR/main 都跑候选的路径，分别证明 merge ref 与实际提交的验证价值后才考虑去掉其一。
- **回滚**：单独撤回触发规则，恢复现有候选触发与全套冒烟，不调整仓库规则。

### A2 — 去掉重叠编译（第二个实现 PR）

- 按 root / Tauri / runtime host 分别建 target 和测试清单，含 lib/bin/test/example/bench 与特殊 target；核实 Windows/Linux、feature 和 Cargo 解析结果。已确认本地 nextest `0.9.152` 接受 `--all-targets`，实施时还要核对 CI 实际使用版本及行为。不能以 `nextest list` 的测试数替代所有 target 都被编译的证据。
- 同一配置先对照旧 `check + nextest` 与候选方案，再移除证实重复的步骤；缺口用最窄 `check` 补上，保留 doctest、ignored 互操作、格式和 slim 覆盖。若启用 `--all-targets` 让 bench 等实际运行、改变副作用或更慢，则改用定向编译而非强推。
- **过线**：测试与编译覆盖无回退，平台专属用例真实通过；Windows full 的三段编译和测试总和以同冷热中位数衡量，**试验目标至少快 2 分钟或 10%**。若未达且未减少维护成本，不保留额外复杂度。
- **回滚**：恢复原三组 `check` 与原 runner/test 配置，保留独立 doctest 步骤。

### A3 / B — 减少剩余 runner 与候选负担

- A3 验证 Ubuntu `pwsh` 后只迁移 `policy-contract`；准备正/负路径、四锁清单、报告失败和 SARIF 配置证据；保留当前 Windows 实现为直接回退点。验证 PR、push 和 release 调用，没有重复 required context。
- B 依次拆开上线：候选冒烟分层 → 原生最小传输 → probe 显式路径 → 候选 ThinLTO A/B。`FULL_PREFIXES` 精化、PowerShell 聚合、nextest 线程调整作为独立后继项，不与包内容改动混做。
- **过线**：候选核心四项和相关变更扩展七项证据完整；正式预检保持七项；验证 DLL/receipt、包 manifest/checksums、对应源码输入与失败诊断。若常规候选省不下至少 2 分钟或减少的传输很少，就不保留额外分支逻辑。涉及 profile 的对比另报包体与启动/冒烟结果。

### C / D — 复测后才决定是否做

- C：先看缓存 key、ref、完整/部分命中、恢复、保存、容量及逐出证据，再选一个试点，不一次改 Rust、Docker、原生和 npm 四类缓存。只有受信任分支写可共享缓存；PR 不写入正式消费者可见的空间。Docker 保留两种 edition 的构建正确性、镜像入口及独立 Trivy。
- D：若发布冒烟仍是瓶颈，先列七项资源依赖。专查动态端口的分配与占用竞态、证据目录、SQLite、用户数据、插件目录、共享环境、GUI/桌面、Job Object、子进程树及取消后清理。只对证明独立的项试并发 `2`；重型或共享资源项串行。保留 JSON schema、各项退出码/失败证据、超时与取消语义。在 hosted Windows 重复验证，包含一个子任务失败和取消工况；稳定性变差立即回到串行。不以无标签预检的结果替代正式标签链路，不为了测量而打公开测试标签。
- 整体判定：第一批以「普通变更减少候选 runner 数」与「同覆盖 Windows full 实时缩短」为主；整条墙钟随平台调度波动，只作观测。可用 **轻负载、热缓存 PR ≤ 20 分钟**、**同级正式发布 ≤ 25 分钟** 作观测目标，不以删除门禁或牺牲冷路径达成，不将不同优化的分钟数相加。

## 6. 交付与验证清单

- **每个实现 PR**：列出修改的工作流与受影响的规则，测有效行数；按范围跑 `actionlint`（含可用的表达式/脚本检查）、分级/路径 fixtures、`Test-GitHubActionsContract.ps1`、开发手册契约、严格有效行数和 `git diff --check`。涉及编译和冒烟的 PR 还要保留对应 hosted job 完整运行证据。
- **涉及依赖 / 工作流 / 镜像 / 发布**：运行 `Test-DependencySecurityContract.ps1` 及真实 `Invoke-DependencySecurityScan.ps1`。涉及发布输入再跑 `Test-StandaloneReleaseContract.ps1`、`Test-ReleaseIntegrityTamper.ps1`、`neuro-ui-ci-layout.test.cjs` 和 `github-release-automation.test.cjs` 等相关契约；不得用改弱后的测试证明旧契约仍成立。
- **合并前**：在 PR 页核对六个必过项都真实完成；确认发布权限、不可变提交、全量扫描、源码与证据没有变化。记录实现前后 run 链接、样本条件、变化幅度、未验证项、回滚改动。若将来单独批准调整 ruleset，先实际验证新旧上下文并行且稳定，再迁移；本计划不依赖调整 ruleset。
- 上述逐阶段方案是最初的建议；整批实施和规则迁移以第 0 节为准。不重打或更改既有 `V0.3.1`。

## 7. 主要参考

- 仓库约束：[开发手册](DEVELOPMENT.md)、[依赖安全政策](DEPENDENCY_SECURITY.md)、[发布证明](release-provenance.md)。
- [GitHub Actions 工作流语法：路径过滤与必过检查](https://docs.github.com/en/actions/writing-workflows/workflow-syntax-for-github-actions)；[GitHub Actions 缓存](https://docs.github.com/en/actions/using-workflows/caching-dependencies-to-speed-up-workflows)。
- [CodeQL Action 固定版本的 diff-informed 实现](https://github.com/github/codeql-action/blob/1bd86f2fdb4b86187fa4059f16f31a3202acc9ea/src/diff-informed-analysis-utils.ts)；[nextest 运行测试及 doctest 限制](https://nexte.st/docs/running/)。
- [Docker BuildKit 在 GitHub Actions 中的缓存及 cache mount 限制](https://docs.docker.com/build/ci/github-actions/cache/)。
