import React, { lazy } from 'react';
import {
  DashboardIcon,
  FileIcon,
  HelpCircleIcon,
  LaptopIcon,
  LayersIcon,
  LockOnIcon,
  ServiceIcon,
  SettingIcon,
  ViewModuleIcon,
} from 'tdesign-icons-react';
import Placeholder from 'pages/Placeholder';
import { IRouter } from '../index';

/**
 * 生成占位页组件。功能页实现后，直接把 Component 换成真实页面即可。
 * @param title 菜单与页面标题
 * @param source 对应 lucky 管理后台的页面 hash
 */
const placeholder = (title: string, source: string) => () => <Placeholder title={title} source={source} />;

/**
 * lucky 管理后台菜单结构（与 lucky 的 web/adminviews/src/components/Pmenu.vue 保持一致）：
 * 总览、程序日志、端口转发、反向代理、动态域名、网络唤醒、安全相关、设置、关于。
 * 路由路径使用英文，菜单文字使用 lucky 中的中文名称。
 */
const luckyRoutes: IRouter[] = [
  {
    path: '/status',
    Component: lazy(() => import('pages/Overview')),
    meta: { title: '总览', Icon: DashboardIcon },
  },
  {
    path: '/log',
    Component: lazy(() => import('pages/Logs')),
    meta: { title: '程序日志', Icon: FileIcon },
  },
  {
    path: '/portforward',
    meta: { title: '端口转发', Icon: LayersIcon },
    children: [
      {
        path: 'rules',
        Component: lazy(() => import('pages/PortForward/Rules')),
        meta: { title: '转发规则' },
      },
      {
        path: 'settings',
        Component: lazy(() => import('pages/PortForward/Settings')),
        meta: { title: '转发设置' },
      },
    ],
  },
  {
    path: '/reverseproxy',
    meta: { title: '反向代理', Icon: ServiceIcon },
    children: [
      {
        path: 'rules',
        Component: placeholder('反向代理规则列表', '#reverseproxylist'),
        meta: { title: '代理规则' },
      },
    ],
  },
  {
    path: '/ddns',
    meta: { title: '动态域名', Icon: ViewModuleIcon },
    children: [
      {
        path: 'tasks',
        Component: lazy(() => import('pages/DDNS/Tasks')),
        meta: { title: '域名列表' },
      },
      {
        path: 'settings',
        Component: lazy(() => import('pages/DDNS/Settings')),
        meta: { title: '域名设置' },
      },
    ],
  },
  {
    path: '/tunnel',
    meta: { title: '内网穿透', Icon: ServiceIcon },
    children: [
      {
        path: 'stun',
        Component: placeholder('STUN', '#stun'),
        meta: { title: 'STUN' },
      },
      {
        path: 'cloudflare-tunnel',
        Component: placeholder('Cloudflare Tunnel', '#cloudflared'),
        meta: { title: 'Cloudflare Tunnel' },
      },
      {
        path: 'frp',
        Component: placeholder('FRP', '#frp'),
        meta: { title: 'FRP' },
      },
    ],
  },
  {
    path: '/fileservice',
    meta: { title: '文件服务', Icon: FileIcon },
    children: [
      {
        path: 'mounts',
        Component: lazy(() => import('pages/FileService/Mounts')),
        meta: { title: '共享目录' },
      },
      {
        path: 'users',
        Component: lazy(() => import('pages/FileService/Users')),
        meta: { title: '用户列表' },
      },
      {
        path: 'webdav',
        Component: lazy(() => import('pages/FileService/WebDav')),
        meta: { title: 'WebDAV' },
      },
      {
        path: 'ftp',
        Component: lazy(() => import('pages/FileService/Ftp')),
        meta: { title: 'FTP' },
      },
      {
        path: 'dlna',
        Component: lazy(() => import('pages/FileService/Dlna')),
        meta: { title: 'DLNA' },
      },
    ],
  },
  {
    path: '/wol',
    meta: { title: '网络唤醒', Icon: LaptopIcon },
    children: [
      {
        path: 'devices',
        Component: placeholder('网络唤醒设备列表', '#wol'),
        meta: { title: '网络唤醒设备列表' },
      },
      {
        path: 'settings',
        Component: placeholder('网络唤醒设置', '#wolset'),
        meta: { title: '网络唤醒设置' },
      },
    ],
  },
  {
    path: '/safe',
    meta: { title: '安全相关', Icon: LockOnIcon },
    children: [
      {
        path: 'ip-filter',
        meta: { title: 'IP过滤设置' },
        children: [
          {
            path: 'whitelist-settings',
            Component: placeholder('白名单设置', '#whitelistset'),
            meta: { title: '白名单设置' },
          },
          {
            path: 'whitelists',
            Component: placeholder('白名单列表', '#whitelists'),
            meta: { title: '白名单列表' },
          },
          {
            path: 'blacklists',
            Component: placeholder('黑名单列表', '#blacklists'),
            meta: { title: '黑名单列表' },
          },
        ],
      },
      {
        path: 'ssl',
        Component: placeholder('SSL证书', '#ssl'),
        meta: { title: 'SSL证书' },
      },
    ],
  },
  {
    path: '/settings',
    Component: placeholder('设置', '#set'),
    meta: { title: '设置', Icon: SettingIcon },
  },
  {
    path: '/about',
    Component: placeholder('关于', '#about'),
    meta: { title: '关于', Icon: HelpCircleIcon },
  },
];

export default luckyRoutes;
