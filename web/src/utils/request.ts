import axios from 'axios';
import { LOGIN_PATH, clearToken, getToken } from './auth';
import { t } from 'i18n';

/**
 * 与 WebStudio 服务端的接口约定：返回 JSON，`ret === 0` 表示成功，否则 `msg` 为错误信息。
 * 例如：{ "ret": 0, ... } 或 { "ret": 401, "msg": "用户名或密码错误" }
 */
const SUCCESS_RET = 0;
const TIMEOUT = 10000;

/**
 * 后端接口基地址，取自环境变量 `VITE_API_BASE_URL`（见 web/.env 与 web/.env.development）。
 * - 开发环境：指向 WebStudio 服务端，例如 `http://127.0.0.1:9409`，前端直接跨域请求后端；
 * - 生产构建：为空，请求同源的 `/api/*`，由服务端托管前端时无需跨域。
 * 末尾的 `/` 会被去掉，避免拼出 `//api/...`；所有接口路径本身仍以 `/api` 开头。
 */
export const API_BASE_URL = (import.meta.env.VITE_API_BASE_URL ?? '').trim().replace(/\/+$/, '');

/**
 * 与后端通信的 axios 实例。
 * baseURL 由 API_BASE_URL 决定：空字符串即同源，非空时直接访问该后端地址。
 */
export const instance = axios.create({
  baseURL: API_BASE_URL,
  timeout: TIMEOUT,
  withCredentials: true,
});

// 每个请求自动带上登录 token；未登录时不带请求头。
instance.interceptors.request.use((config) => {
  const token = getToken();
  if (token) {
    config.headers.Authorization = `Bearer ${token}`;
  }
  return config;
});

/**
 * 以 blob 方式请求（如文件下载）时，错误响应体是 Blob 而不是对象，取不到 `msg`。
 * 这里把 Blob 按 JSON 读出，取出其中的 `msg`；读取或解析失败时返回 undefined。
 */
const readBlobMessage = async (data: unknown): Promise<string | undefined> => {
  if (!(data instanceof Blob)) {
    return undefined;
  }
  try {
    const parsed = JSON.parse(await data.text());
    return typeof parsed?.msg === 'string' ? parsed.msg : undefined;
  } catch {
    return undefined;
  }
};

instance.interceptors.response.use(
  (response) => {
    const { data } = response;
    if (data && typeof data === 'object' && 'ret' in data) {
      if (data.ret === SUCCESS_RET) {
        return data;
      }
      // 业务错误：把后端 msg 抛给调用方统一处理
      return Promise.reject(new Error(data.msg || t('请求失败')));
    }
    // 非约定格式（如纯文本接口）原样返回
    return data;
  },
  async (error) => {
    const status = error?.response?.status;
    const msg =
      error?.response?.data?.msg ||
      (await readBlobMessage(error?.response?.data)) ||
      error?.message ||
      t('网络请求失败');
    // 401 表示未登录或登录已失效：清除本地登录态并回到登录页。
    // 在登录页本身时不跳转，避免登录失败（同样是 401）时页面刷新。
    if (status === 401 && window.location.pathname !== LOGIN_PATH) {
      clearToken();
      window.location.assign(LOGIN_PATH);
    }
    return Promise.reject(new Error(msg));
  },
);

/**
 * 发起 POST 请求并返回业务数据。
 * 响应拦截器已剥离外层，这里只做类型标注。
 */
export async function post<T>(url: string, data?: unknown): Promise<T> {
  return (await instance.post(url, data)) as unknown as T;
}

/**
 * 发起 GET 请求并返回业务数据。
 */
export async function get<T>(url: string): Promise<T> {
  return (await instance.get(url)) as unknown as T;
}

/**
 * 发起 PUT 请求并返回业务数据。
 */
export async function put<T>(url: string, data?: unknown): Promise<T> {
  return (await instance.put(url, data)) as unknown as T;
}

/**
 * 发起 DELETE 请求并返回业务数据。
 */
export async function del<T>(url: string): Promise<T> {
  return (await instance.delete(url)) as unknown as T;
}

export default instance;
