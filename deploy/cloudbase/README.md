# CloudBase 云托管部署入口

从仓库根目录构建，Dockerfile 路径为 `backend/Dockerfile`。服务端口与 `PORT` 保持一致，默认 8080。M2 的数据库和对象存储迁移完成前，不应作为生产服务部署。

小程序通过 `wx.cloud.callContainer` 调用服务，须将小程序关联目标环境，并在请求头指定 `X-WX-SERVICE`。Web 前端如继续使用，需要单独配置公网入口和允许的来源。
