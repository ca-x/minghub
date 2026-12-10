# 上游参考源码

`core/` 使用 EasyTier `v2.6.4`，`pro-app/` 使用 EasyTier Pro App `v1.0.8`，`installer/` 使用采集时 `main` 的固定提交。精确提交、原始仓库和文件校验统计见 [SOURCES.json](SOURCES.json)。

快照保留上游目录结构及原有许可证和声明。EasyTier 为 LGPL-3.0，Pro App 为 AGPL-3.0。Installer 快照未提供独立许可证文件，之后如需对外分发应先核实授权。上游 Git LFS 资源已下载并按原始指针校验。此仓库收录源码参考，未收录平台安装发布包。

上游快照全部文件的 SHA-256 清单见 [SHA256SUMS](SHA256SUMS)。Android JNI 二进制和字体资源在内网仓库使用 Git LFS 保存。核对本地文件可在 `references/` 内运行 `sha256sum -c SHA256SUMS`。源码构建和组网部署尚未执行。
