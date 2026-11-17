# LetsOrder 小程序（M1）

Taro + React + TypeScript。当前已接入现有账号登录/注册、邀请码加入、聚餐及菜品只读浏览。编辑、评分、照片和管理功能在 M3 实现。

## 启动

1. 将 `src/api/config.ts` 中的 CloudBase 环境 ID 和云托管服务名替换为测试环境值。
2. 将 `project.config.json` 的 `appid` 改为实际小程序 AppID，并将小程序关联到该 CloudBase 环境。
3. 在本目录运行 `npm install`，然后运行 `npm run dev:weapp`。
4. 用微信开发者工具打开本目录；项目根配置指向 `dist/`。

测试环境需要已有可调用的后端云托管服务。M2 完成前，当前仓库的后端尚未具备正式云托管部署能力。首版保留账号口令登录；微信身份登录将在后续单独设计。生产数据不得使用 `touristappid`。

## 结构

- `api/`：CloudBase `callContainer` 与业务请求。
- `stores/`：本地会话。
- `pages/`：首页、登录、邀请码加入、聚餐详情。
- `packages/`：后续管理与回顾分包。
- `shared/`：仓库根目录中的传输层 TypeScript 契约。
