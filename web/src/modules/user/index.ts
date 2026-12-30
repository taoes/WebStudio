import { createSlice, createAsyncThunk } from '@reduxjs/toolkit';
import type { RootState } from '../store';
import { get, post } from 'utils/request';
import { clearToken, getToken, setToken } from 'utils/auth';

const namespace = 'user';

/** 登录表单参数。 */
export interface ILoginParams {
  username: string;
  password: string;
}

/** 登录接口返回：签发的 token 与用户名。 */
interface ILoginResult {
  ret: number;
  token: string;
  username: string;
}

/** 当前登录用户信息。 */
export interface IUserInfo {
  username: string;
}

interface IUserState {
  /** 当前 token，空串表示未登录。 */
  token: string;
  /** 当前用户信息，未登录或未获取时为空对象。 */
  userInfo: Partial<IUserInfo>;
}

const initialState: IUserState = {
  // 启动时从 localStorage 恢复登录态；token 是否仍有效由服务端在请求时校验。
  token: getToken(),
  userInfo: {},
};

/** 登录：校验账号密码，成功后服务端会使之前的 token 全部失效。 */
export const login = createAsyncThunk(`${namespace}/login`, (params: ILoginParams) =>
  post<ILoginResult>('/api/auth/login', params),
);

/**
 * 登出：通知服务端清空会话。即使请求失败（如 token 已过期）也要清除本地登录态，
 * 因此这里吞掉错误，由 extraReducers 统一清理。
 */
export const logout = createAsyncThunk(`${namespace}/logout`, async () => {
  try {
    await post('/api/auth/logout');
  } catch {
    // 忽略：服务端会话已失效或网络异常，本地仍需退出。
  }
});

/** 查询当前 token 对应的用户。 */
export const getUserInfo = createAsyncThunk(`${namespace}/getUserInfo`, () =>
  get<{ ret: number; username: string }>('/api/auth/me'),
);

const userSlice = createSlice({
  name: namespace,
  initialState,
  reducers: {
    /**
     * 只在本地清除登录态，不请求服务端。
     * 用于服务端会话已经失效的场景，例如修改密码成功后 token 被服务端清空。
     */
    clearSession: (state) => {
      clearToken();
      state.token = '';
      state.userInfo = {};
    },
  },
  extraReducers: (builder) => {
    builder
      .addCase(login.fulfilled, (state, action) => {
        setToken(action.payload.token);
        state.token = action.payload.token;
        state.userInfo = { username: action.payload.username };
      })
      .addCase(logout.fulfilled, (state) => {
        clearToken();
        state.token = '';
        state.userInfo = {};
      })
      .addCase(getUserInfo.fulfilled, (state, action) => {
        state.userInfo = { username: action.payload.username };
      });
  },
});

export const { clearSession } = userSlice.actions;

/** 读取用户状态。 */
export const selectUser = (state: RootState) => state.user;

export default userSlice.reducer;
