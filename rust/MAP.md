# MingHub 迁移状态

来源 `go-console-archive` 标签 `b9abb2d`，上游 EasyTier `7141ec4`。范围见 [迁移计划](../docs/superpowers/plans/2026-12-13-minghub.md)。

| 单元 | 状态 | 路径与验收 |
| --- | --- | --- |
| hashutil | Check gate passed；Hash 双向联调通过 | `rust/app/src/password.rs`，详见 `PORTING.md` |
| configsrv、consolecfg | 独立实现，已联调 | `control.rs`、`relay.rs`、`main.rs`；官方配置会话与中继数据传输 |
| store | 新库建表与隔离已测试 | `store.rs`；旧 SQLite 数据迁移不在范围内 |
| netcfg、nodeauth | 部分覆盖 | `policy.rs`、`control.rs`；采用官方字段和密钥审批 |
| api、cmd/console | 部分覆盖 | `api.rs`、`web/`；新 REST 与管理界面 |

详细测试与非等价范围见 `PORTING.md`。原分支未修改，不在仓库中保留可运行的 Go 回退路径。
