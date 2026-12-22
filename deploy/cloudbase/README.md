# CloudBase 云托管部署入口

从仓库根目录 `.` 构建，使用根目录的默认 `Dockerfile`；云托管控制台的「目标目录」填 `.`，Dockerfile 名称填 `Dockerfile`。不要将目标目录设为 `backend/`，因为构建需要仓库根目录的 `Cargo.toml` 和 `Cargo.lock`。`backend/Dockerfile` 保留给支持独立指定 Dockerfile 路径且仍使用仓库根目录构建上下文的工具。服务端口与 `PORT` 保持一致，默认 8080。

共享 PG 模式的环境变量：`LETSORDER_DATABASE_BACKEND=cloudbase_rpc`、`CLOUDBASE_ENV_ID`、`CLOUDBASE_APIKEY`（CloudBase 注入）或 `CLOUDBASE_API_KEY`（手动配置）、`LETSORDER_ADMIN_PASSWORD`（至少 12 位）。**不需要 `DATABASE_URL`**。先在同一 CloudBase 环境的 PostgreSQL SQL 编辑器依次应用 `backend/migrations/0001_initial.sql`、`0003_cloudbase_auth_rpc.sql`、`0004_cloudbase_gathering_rpc.sql`、`0005_cloudbase_menu_rpc.sql`、`0006_cloudbase_review_rpc.sql`、`0007_cloudbase_lifecycle_rpc.sql`、`0008_cloudbase_photo_rpc.sql`、`0009_cloudbase_expiry_rpc.sql`；`0002_cloudbase_rpc_probe.sql` 是连接探针，若尚未创建也需应用。云托管启动会调用探针并校准管理员密码，缺少迁移时会明确报错。CloudBase RPC 网关可能不强制执行函数的 `GRANT EXECUTE`，业务函数在函数体内检查 `service_role`。

当前共享 PG 路由覆盖登录、注册、会话、聚餐创建与列表、邀请码加入、菜单增改查、锁定与评分、修改截止时间、归档、认领主办人。照片接口需要单独启用；其他尚未迁移的接口返回 HTTP 501。

标准／独享 PG 的 TCP 模式保持 `LETSORDER_DATABASE_BACKEND=tcp`（默认），并配置 `DATABASE_URL`；镜像设置 `LETSORDER_ENV=production`，启动时检查照片挂载目录可写。

使用照片功能时，在云托管服务的「存储挂载」中将**私有** CloudBase/COS 桶目录挂载到容器 `/app/resources/uploads`。该目录不可公开读取；照片只能经后端的鉴权路由 `/resources/uploads/:filename` 访问。TCP 模式始终检查挂载。共享 PG 模式需在挂载就绪后设置 `LETSORDER_ENABLE_PHOTOS=1`，启用时也会检查目录可写；未启用时照片接口返回 HTTP 503。照片文件写入与 PG RPC 不共享事务，后端会在 RPC 失败时删除文件，删除照片时立即清理文件与记录，失败的清理会在下一次照片列表请求中重试；异常中断可能留下孤立文件，后续需补充扫描清理。

共享 PG 模式不依赖容器后台定时任务。聚餐列表、聚餐详情以及评分／照片列表请求会触发到期锁定；因此即使云托管实例空闲后暂停 CPU，用户再次访问时也能得到正确状态。

本地等效环境：设置 `LETSORDER_ADMIN_PASSWORD`，在仓库根目录运行 `docker compose -f deploy/compose.yaml up --build`。本机需已安装 Docker Compose 插件并启动 Docker daemon。

小程序通过 `wx.cloud.callContainer` 调用服务，须将小程序关联目标环境，并在请求头指定 `X-WX-SERVICE`。Web 前端如继续使用，需要单独配置公网入口和允许的来源。

若小程序请求收到 CloudBase 网关生成的 HTML `503 Service Temporarily Unavailable`，先按响应中的 `X-Cloudbase-Request-Id` 在云托管访问日志中定位请求，并检查当时的实例数、冷启动、版本流量和容器重启。服务缩容到 0 时可能在冷启动期间暂不可用；面向持续使用的小程序，可把最小实例数设为 1，但会增加持续运行费用。创建聚餐等写请求收到 503 后不要自动重试，先查聚餐列表，避免重复创建。
