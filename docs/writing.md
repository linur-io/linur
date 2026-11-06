# Writing

文档正文、代码注释、提交信息的写法。一条规则：用系统里已有的名字。

## 名字

每个东西在系统里已经有名字——`make verify`、`hal`、`x86-boot`、`verify/report.json`。写那个名字，不要给它另起一个比喻。

| 不要写 | 写 |
|---|---|
| 门禁 / gate / machine gate | `make verify`；指判据时写「验收」/ acceptance |
| 冒烟 / smoke path / smoke kernel | 最小启动验证 / the minimal boot path |
| 落地 / re-land / land | 实现、合入、恢复 |
| 钉住 / 把子模块钉到 tag 上 | 固定到 tag `v0.1.1`（英文 `pinned to a tag` 保留） |
| 跑绿 / 全绿 / green | 全部通过 |
| 种子提交 / seed commit | 第一个提交 |
| 接缝 / seam | `hal` 接口 |
| 骨架 / skeleton | `/dev` 目录与设备节点 |
| 垫片 / shim | `extern "C"` 声明、M 模式 SBI 实现 |
| 坑 / pitfalls | 故障记录 |
| 对齐 / 对齐清单 | 与 0.11 一致 / 保真度清单（parity checklist） |
| 退役 / retire a crate | 移除 |
| 带宽 / bandwidth | 每周能验证的里程碑数 |
| 长出 / grow | 写出、增加 |
| 走查 / walk a demo | 逐项检查、按脚本跑一遍 |

## 句子

- 不写翻案腔：不是…而是…、看似…实则…、真正的 X 是 Y。对比拆成两句陈述，两侧信息都留下。
- 不写商业黑话：赋能、抓手、闭环、沉淀、对齐、打法、颗粒度、底层逻辑、范式。
- 程度词带数字或具体后果，不用「显著」「大幅」「极致」「丝滑」「优雅」「强大」。
- 英文不写 leverage、robust、seamless、holistic、scalable；写具体动作和条件。

## 机械约定

- 命令、路径、标识符用反引号。
- `docs/spec/*.zh.md` 是英文版的译本：改一版就在同一个提交里改另一版，以英文版为准。
- 引用内核实现文档写 `docs/kernel/<名字>.md §N`；改动某节编号时，在同一个提交里用
  `grep -rn 'docs/kernel/<名字>\.md §'` 改完所有引用。
- 新文档的落点：新子系统 → `docs/kernel/<子系统名>.md`；已有子系统的新里程碑写进那篇；
  操作手册 → `docs/guides/`；v1.0 验收相关的契约 → `docs/spec/`，带 `.zh.md` 译本。
  只有被跟踪的文档进 `docs/`。
