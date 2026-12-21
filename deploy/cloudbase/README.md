# CloudBase 云托管部署入口

从仓库根目录 `.` 构建，使用根目录的默认 `Dockerfile`；云托管控制台的「目标目录」填 `.`，Dockerfile 名称填 `Dockerfile`。不要将目标目录设为 `backend/`，因为构建需要仓库根目录的 `Cargo.toml` 和 `Cargo.lock`。`backend/Dockerfile` 保留给支持独立指定 Dockerfile 路径且仍使用仓库根目录构建上下文的工具。服务端口与 `PORT` 保持一致，默认 8080。

必填环境变量：`DATABASE_URL`（CloudBase PostgreSQL 连接串）、`LETSORDER_ADMIN_PASSWORD`（至少 12 位）。镜像设置 `LETSORDER_ENV=production`，启动时会检查照片挂载目录可写。

在云托管服务的「存储挂载」中将**私有** CloudBase/COS 桶目录挂载到容器 `/app/resources/uploads`。该目录不可公开读取；照片只能经后端的鉴权路由 `/resources/uploads/:filename` 访问。挂载缺失时服务会拒绝启动，避免照片写入容器临时磁盘。

本地等效环境：设置 `LETSORDER_ADMIN_PASSWORD`，在仓库根目录运行 `docker compose -f deploy/compose.yaml up --build`。本机需已安装 Docker Compose 插件并启动 Docker daemon。

小程序通过 `wx.cloud.callContainer` 调用服务，须将小程序关联目标环境，并在请求头指定 `X-WX-SERVICE`。Web 前端如继续使用，需要单独配置公网入口和允许的来源。
