# 历史记录

给谁看：想查某一项改动当时是怎么定的、怎么验证的人。
读完你能知道：每份旧文档记了什么，它说的内容现在写在哪份文档里。
适用版本：各份文档自己的版本。更新：2026-12-13。

这里放着以前的方案和报告。它们说的是当时的情况，不再更新。里面的文件路径、测试数量、版本号，多半和现在的代码对不上。

## 一览

按写的先后排。

| 文件 | 写于 | 记了什么 | 现在写在哪 |
|---|---|---|---|
| [OPTIMIZATION_COMPLETED.md](OPTIMIZATION_COMPLETED.md) | 2026-04-06 | 第一轮优化做了什么。正则表达式只编译一次，`.gitignore` 和 `Cargo.toml` 的发布设置 | 没有单独的文档，结果都在代码里 |
| [PROJECT_UPGRADE_SUMMARY.md](PROJECT_UPGRADE_SUMMARY.md) | 2026-04-06 | 第一轮优化的总结。核心库和图形界面各改了什么，怎么验证，对外的接口有没有变 | 同上 |
| [GUI_REWRITE_COMPLETED.md](GUI_REWRITE_COMPLETED.md) | 2026-10 | 图形界面重写以后又做的简化。选文件的对话框改成同步调用，重复的错误处理合并 | 没有单独的文档。图形界面还没有发布 |
| [OPTIMIZATION_REPORT.md](OPTIMIZATION_REPORT.md) | 2026-10-08 | 给项目做的一次检查。优点、问题、按优先级排的改进建议 | 没有单独的文档。当时的建议，做成的都在代码里 |
| [UPGRADE_PLAN.md](UPGRADE_PLAN.md) | 2026-10-08 | 从 0.1.1 升到 0.2.0 的计划。性能、图形界面、测试、持续集成 | [升级与迁移](../upgrading.md) |
| [XFDF_CAPABILITY_UPGRADE_PLAN.md](XFDF_CAPABILITY_UPGRADE_PLAN.md) | 2026-10-08 | 给注释加高级属性的计划。引出线、虚线、用途、链接、插入符，以及还没做的涂黑、附件、表单 | [支持清单](../../ANNOTATION_SUPPORT.md)。还没做的部分在[和 WebViewer 互通的后续计划](../webviewer-plan.md) |
| [XFDF_UPGRADE_PROGRESS.md](XFDF_UPGRADE_PROGRESS.md) | 2026-10-14 | 上面那份计划的前两批是怎么做的。每一批改了什么，加了哪些测试 | [升级与迁移](../upgrading.md) |
| [WEBVIEWER_COMPATIBILITY_PLAN.md](WEBVIEWER_COMPATIBILITY_PLAN.md) | 2026-12-12 | 和 Apryse WebViewer 完全兼容的改造方案。24 个问题、分阶段的计划、三份实机记录 | 规则和实测结果在[和 WebViewer 互通](../webviewer.md)。还没做的阶段在[后续计划](../webviewer-plan.md) |
| [WEBVIEWER_REVIEW_FIXES.md](WEBVIEWER_REVIEW_FIXES.md) | 2026-12-12 | 上一份方案做完后的代码审查。查出的问题怎么改的，0.2.1 里三个修复的验证记录 | [升级与迁移](../upgrading.md)、[和 WebViewer 互通](../webviewer.md) |
| [INSTALL_AND_PUBLISH_STATUS.md](INSTALL_AND_PUBLISH_STATUS.md) | 2026-04 写，一直更新到 0.2.1 | 安装方法和发版的步骤 | [快速上手](../quickstart.md)、[命令行手册](../../cli/README.md)、[开发指南](../develop.md) |
| [CODE_CLEANUP_PLAN.md](CODE_CLEANUP_PLAN.md) | 2026-12-13 | 代码和目录整理的方案。问题清单、14 个批次的计划和进度、验证的做法、需要你定的事 | 改代码的规矩、检查和发版在[开发指南](../develop.md)。0.3.0 的变化在[升级与迁移](../upgrading.md)。工具的用法在 [tools/ 的说明](../../tools/README.md) |

## 怎么用这些文档

- 查一个行为为什么是这样，先看上面“现在写在哪”一栏的现行文档。现行文档只说做法、不说原因时，再回来查当时的那一份。
- 这些文档里的路径是当时的。`src/pdf.rs`、`src/xfdf.rs`、`src/annotation.rs` 三个文件，2026-12-13 拆成了 `src/pdf/`、`src/xfdf/`、`src/annotation/` 三个目录。测试文件也按行为重新分过。现在的结构见[开发指南](../develop.md)。
- 要在 WebViewer 里做实机验证，工具还在，做法见[它的说明](../../tools/webviewer-check/README.md)。
