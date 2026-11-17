# 小程序 M1 范围与接口清单

## 首版用户流程

账号登录或首次注册 → 输入/接收邀请码 → 加入聚餐 → 查看菜单 → 添加/修改菜品 → 锁定后评分与照片回顾。当前 M1 已实现前四步的基础页面；后续交互在 M3 接入。

## 模块对应

| 模块 | 现有接口 | 小程序阶段 |
| --- | --- | --- |
| 账号 | `POST /api/auth/login`, `POST /api/auth/register`, `GET /api/auth/me` | M1 基础接入 |
| 聚餐/邀请 | `GET /api/gatherings`, `GET /api/gatherings/:inviteCode`, `POST /api/gatherings/invite/:code/participants` | M1 基础接入 |
| 菜单 | `GET /api/gatherings/:id/menu-items`, `POST` 同路径, `PATCH /api/menu-items/:id` | M1 只读；M3 编辑 |
| 评分 | `GET /api/gatherings/:id/menu-ratings`, `POST /api/menu-items/:id/rating` | M3 |
| 照片 | `GET/POST /api/gatherings/:id/photos` | M3；依赖 M2 对象存储 |
| 管理 | `POST /api/gatherings`, `PATCH/DELETE /api/gatherings/:id`, `POST /api/gatherings/:id/lock` | M3 |

共享目录只放传输层类型和纯函数；Web 和小程序各自维护网络、路由、存储和 UI 代码。M2 将添加 `backend/Dockerfile`、PostgreSQL 迁移、`backend/src/auth/`、`backend/src/storage/` 和 `deploy/` 实际部署文件。
