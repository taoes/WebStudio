import { get } from 'utils/request';

/**
 * 健康检查接口的返回结构，与服务端 `server/src/api/mod.rs` 中的 HealthResponse 保持一致。
 * 注意：响应拦截器只在 ret === 0 时放行，因此这里拿到的就是业务数据本身。
 */
export interface IHealth {
  /** 服务状态，固定为 ok */
  status: string;
  /** 后端版本号，取自 server/Cargo.toml */
  version: string;
}

/**
 * 读取后端状态与版本号。接口无需登录，关于页用它显示后端版本。
 */
export const getHealth = () => get<IHealth>('/api/health');
