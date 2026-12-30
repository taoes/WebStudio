/**
 * 登录态相关的常量与 token 读写。
 *
 * token 保存在 localStorage，由 `utils/request.ts` 自动放入 `Authorization: Bearer <token>` 请求头。
 * 后端只保持一个有效 token，新登录会使旧 token 失效。
 */

/** token 在 localStorage 中的键名。 */
export const TOKEN_STORAGE_KEY = 'webstudio-token';
/** 登录页路径。 */
export const LOGIN_PATH = '/login';
/** 登录后的首页路径。 */
export const HOME_PATH = '/status';

/** 读取本地保存的 token，不存在时返回空串。 */
export function getToken(): string {
  return localStorage.getItem(TOKEN_STORAGE_KEY) || '';
}

/** 保存 token 到本地。 */
export function setToken(token: string): void {
  localStorage.setItem(TOKEN_STORAGE_KEY, token);
}

/** 清除本地 token。 */
export function clearToken(): void {
  localStorage.removeItem(TOKEN_STORAGE_KEY);
}
