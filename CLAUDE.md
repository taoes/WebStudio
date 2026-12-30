# WebStudio 项目说明

## 语言

- 与用户的所有交流、解释、总结、提问都使用中文回答。
- 代码注释、提交说明等若无特殊要求，也使用中文。

## 目录结构

- `web/`：前端工程（Vite + React + TypeScript + TDesign React），所有前端代码与依赖都放在这里，不要直接放在项目根目录。
- `server/`：后端工程（Rust + Axum），提供 `/api` 接口并托管 `web/dist` 构建产物。Cargo 工程与代码都放在这里。
- `docs/`：文档。
