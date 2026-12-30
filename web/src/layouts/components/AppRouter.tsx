import React, { Suspense, memo, useEffect } from 'react';
import { Routes, Route, Navigate, useLocation } from 'react-router-dom';
import { Layout, Loading } from 'tdesign-react';
import routers, { IRouter } from 'router';
import { useAppDispatch, useAppSelector } from 'modules/store';
import { getUserInfo, selectUser } from 'modules/user';
import { HOME_PATH, LOGIN_PATH } from 'utils/auth';
import { resolve } from 'utils/path';
import Page from './Page';
import Style from './AppRouter.module.less';

const { Content } = Layout;

type TRenderRoutes = (routes: IRouter[], parentPath?: string, breadcrumbs?: string[]) => React.ReactNode[];
/**
 * 渲染应用路由
 * @param routes
 * @param parentPath
 * @param breadcrumb
 */
const renderRoutes: TRenderRoutes = (routes, parentPath = '', breadcrumb = []) =>
  routes.map((route, index: number) => {
    const { Component, children, redirect, meta } = route;
    const currentPath = resolve(parentPath, route.path);
    let currentBreadcrumb = breadcrumb;

    if (meta?.title) {
      currentBreadcrumb = currentBreadcrumb.concat([meta?.title]);
    }

    if (redirect) {
      // 重定向
      return <Route key={index} path={currentPath} element={<Navigate to={redirect} replace />} />;
    }

    if (Component) {
      // 有路由菜单
      return (
        <Route
          key={index}
          path={currentPath}
          element={
            <Page isFullPage={route.isFullPage} breadcrumbs={currentBreadcrumb}>
              <Component />
            </Page>
          }
        />
      );
    }
    // 无路由菜单
    return children ? renderRoutes(children, currentPath, currentBreadcrumb) : null;
  });

const AppRoutes = () => (
  <Content>
    <Suspense
      fallback={
        <div className={Style.loading}>
          <Loading />
        </div>
      }
    >
      <Routes>{renderRoutes(routers)}</Routes>
    </Suspense>
  </Content>
);

/**
 * 登录守卫：未登录只能访问登录页，其他路径统一跳转到登录页；
 * 已登录时访问登录页则回到首页。
 */
const AppRouter = () => {
  const location = useLocation();
  const dispatch = useAppDispatch();
  const { token, userInfo } = useAppSelector(selectUser);
  const onLoginPage = location.pathname === LOGIN_PATH;

  // 刷新页面后只恢复了 token，需要向服务端查询用户名。token 失效时请求拦截器会回到登录页。
  useEffect(() => {
    if (token && !userInfo.username) {
      dispatch(getUserInfo());
    }
  }, [token, userInfo.username]);

  if (!token && !onLoginPage) {
    return <Navigate to={LOGIN_PATH} replace />;
  }
  if (token && onLoginPage) {
    return <Navigate to={HOME_PATH} replace />;
  }
  return <AppRoutes />;
};

export default memo(AppRouter);
