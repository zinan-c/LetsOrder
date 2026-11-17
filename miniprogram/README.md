# LetsOrder 小程序

Taro + React + TypeScript。已接入账号登录/注册、邀请码加入、菜单协作、聚餐管理，以及锁定后的评分和照片回顾。

## 启动

1. 将 `src/api/config.ts` 中的 CloudBase 环境 ID 和云托管服务名替换为测试环境值。
2. 将 `project.config.json` 的 `appid` 改为实际小程序 AppID，并将小程序关联到该 CloudBase 环境。
3. 在本目录运行 `npm install`，然后运行 `npm run dev:weapp`。
4. 用微信开发者工具打开本目录；项目根配置指向 `dist/`。

测试环境需要已有可调用的后端云托管服务，并配置 PostgreSQL 和私有照片存储挂载，详见 [CloudBase 部署说明](../deploy/cloudbase/README.md)。首版保留账号口令登录；微信身份登录将在后续单独设计。生产数据不得使用 `touristappid`。

## 结构

- `api/`：CloudBase `callContainer` 与业务请求。
- `stores/`：本地会话。
- `pages/`：首页、登录、邀请码加入、聚餐详情及菜单编辑。
- `packages/admin/`：创建、锁定、归档聚餐和主持人管理。
- `packages/review/`：锁定后的评分和照片回顾。
- `shared/`：仓库根目录中的传输层 TypeScript 契约。

## M3 验收

本地执行 `npm run typecheck` 和 `npm run build:weapp`。构建产物在 `dist/`，包括管理和回顾分包。小程序前端通过 `wx.cloud.callContainer` 请求云托管后端；照片上传使用带认证请求的 multipart，照片查看也经过后端成员鉴权。

在真实 CloudBase 测试环境中，仍需用微信开发者工具逐项验证：注册或登录后凭邀请码加入、两名参与者同时编辑同一道菜产生修订号冲突、管理员创建聚餐并交付主持人认领码、主持人锁定、参与者评分和上传不超过 8 MB 的照片、非成员无法查看照片、归档后只读。当前仓库没有可用于这组端到端验收的 CloudBase 环境 ID、服务名和小程序 AppID。
