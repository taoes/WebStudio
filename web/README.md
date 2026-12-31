# WebStudio 前端（web）

基于 [TDesign React Starter](https://tdesign.tencent.com/starter/docs/react/get-started) 初始化，
菜单结构与 [lucky](https://github.com/gdy666/lucky) 管理后台保持一致。

## 开发

```bash
npm install
npm run dev        # 开发服务器（端口 3003）
```

开发服务器不再代理 `/api`，前端直接请求后端地址，由环境变量 `VITE_API_BASE_URL` 决定（见 `.env.development`，默认 `http://127.0.0.1:9409`）：

```bash
# 后端不在默认地址时，临时指定（环境变量优先于 .env 文件）
VITE_API_BASE_URL=http://127.0.0.1:9409 npm run dev
```

- 后端需要允许开发页面的来源：服务端环境变量 `WEBSTUDIO_CORS_ORIGINS` 默认包含 `http://localhost:3003` 与 `http://127.0.0.1:3003`。开发端口不同时，请在启动服务端时把对应来源加入该变量（逗号分隔）。
- 生产构建的 `VITE_API_BASE_URL` 为空，接口与页面同源，由服务端托管前端，无需跨域。

## 构建

```bash
npm run build      # 产物输出到 dist/，由 server 托管
```

## 登录

- 未登录访问任何页面都会跳转到 `/login`，登录后回到首页。
- 默认账号 `admin` / `admin`，接口与 token 机制见 [server/README.md](../server/README.md)。
- token 保存在 localStorage（键 `webstudio-token`），每个请求自动带上 `Authorization` 头。
- 服务端返回 401（未登录或 token 已被新登录替换）时，前端会清除本地登录态并回到登录页。

## 目录说明

- `src/pages/Login`：登录页，布局参考 TDesign React Starter 的登录页。
- `src/router/index.ts`：路由表，登录页为全屏布局。
- `src/router/modules/lucky.tsx`：与 lucky 对齐的菜单与路由，功能页实现后替换 `placeholder(...)`。
- `src/layouts/components/AppRouter.tsx`：登录守卫与路由渲染。
- `src/modules/user`：登录、登出、当前用户状态。
- `src/utils/request.ts`：与服务端通信的 axios 实例，约定 `ret === 0` 为成功，自动带 token，401 时回到登录页。
- `src/utils/auth.ts`：token 读写与登录相关常量。
