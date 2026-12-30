import React, { lazy } from 'react';
import { BrowserRouterProps } from 'react-router-dom';
import luckyRoutes from './modules/lucky';

export interface IRouter {
  path: string;
  redirect?: string;
  Component?: React.FC<BrowserRouterProps> | (() => any);
  /**
   * 当前路由是否全屏显示
   */
  isFullPage?: boolean;
  /**
   * meta未赋值 路由不显示到菜单中
   */
  meta?: {
    title?: string;
    Icon?: React.FC;
    /**
     * 侧边栏隐藏该路由
     */
    hidden?: boolean;
    /**
     * 单层路由
     */
    single?: boolean;
  };
  children?: IRouter[];
}

/**
 * 应用路由表：菜单结构与 lucky 管理后台保持一致（见 modules/lucky.tsx）。
 * 404 兜底页放在最后，匹配不到的路径统一显示 404。
 */
const routes: IRouter[] = [
  {
    path: '/',
    redirect: '/status',
  },
  {
    // 修改密码页：不出现在侧边栏菜单中，从顶栏用户菜单进入
    path: '/user/password',
    Component: lazy(() => import('pages/ChangePassword')),
    meta: { title: '修改密码', hidden: true },
  },
  {
    // 登录页为全屏布局，不显示侧边栏与顶栏；路由守卫在 AppRouter 中实现
    path: '/login',
    Component: lazy(() => import('pages/Login')),
    isFullPage: true,
  },
  ...luckyRoutes,
  {
    path: '*',
    Component: lazy(() => import('pages/NotFound')),
  },
];

export default routes;
