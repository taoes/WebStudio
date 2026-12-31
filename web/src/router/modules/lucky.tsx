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
  TerminalIcon,
  ViewModuleIcon,
  WebIcon,
} from 'tdesign-icons-react';
import Placeholder from 'pages/Placeholder';
import { IRouter } from '../index';
import type { IpRuleKind } from 'services/ipaccess';

/**
 * 生成占位页组件。功能页实现后，直接把 Component 换成真实页面即可。
 * @param title 菜单与页面标题
 * @param source 对应 lucky 管理后台的页面 hash
 */
const placeholder = (title: string, source: string) => () => <Placeholder title={title} source={source} />;

/**
 * 生成 IP 名单页的懒加载组件。白名单与黑名单共用 pages/Security/IpAccess/Lists，
 * 这里包装一层并传入 kind，使两个路由各自展示对应的名单。
 * @param kind 名单种类
 */
const ipRuleListPage = (kind: IpRuleKind) =>
  lazy(() =>
    import('pages/Security/IpAccess/Lists').then((module) => ({
      default: () => <module.default kind={kind} />,
    })),
  );

/**
 * lucky 管理后台菜单结构（与 lucky 的 web/adminviews/src/components/Pmenu.vue 保持一致）：
 * 总览、程序日志、端口转发、Web 服务、动态域名、网络唤醒、安全相关、设置、关于。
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
    meta: { title: 'Web 服务', Icon: WebIcon },
    children: [
      {
        path: 'rules',
        Component: lazy(() => import('pages/ReverseProxy/Rules')),
        meta: { title: '服务列表' },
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
        path: 'protocols',
        Component: lazy(() => import('pages/FileService/Protocols')),
        meta: { title: '协议服务' },
      },
    ],
  },
  {
    path: '/wol',
    meta: { title: '网络唤醒', Icon: LaptopIcon },
    children: [
      {
        path: 'devices',
        Component: lazy(() => import('pages/Wol/Devices')),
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
    path: '/webterminal',
    meta: { title: 'Web 终端', Icon: TerminalIcon },
    children: [
      {
        path: 'connections',
        Component: lazy(() => import('pages/WebTerminal/Connections')),
        meta: { title: '连接列表' },
      },
      {
        path: 'sessions',
        Component: lazy(() => import('pages/WebTerminal/Sessions')),
        meta: { title: '会话列表' },
      },
    ],
  },
  {
    path: '/safe',
    meta: { title: '安全相关', Icon: LockOnIcon },
    children: [
      {
        path: 'ip-filter',
        meta: { title: 'IP访问管理' },
        children: [
          {
            path: 'access-settings',
            Component: lazy(() => import('pages/Security/IpAccess/Settings')),
            meta: { title: '访问设置' },
          },
          {
            path: 'whitelists',
            Component: ipRuleListPage('whitelist'),
            meta: { title: '白名单列表' },
          },
          {
            path: 'blacklists',
            Component: ipRuleListPage('blacklist'),
            meta: { title: '黑名单列表' },
          },
        ],
      },
      {
        path: 'ssl',
        Component: lazy(() => import('pages/Security/Ssl')),
        meta: { title: 'SSL证书' },
      },
    ],
  },
  {
    path: '/settings',
    Component: lazy(() => import('pages/Settings')),
    meta: { title: '系统设置', Icon: SettingIcon },
  },
  {
    path: '/about',
    Component: lazy(() => import('pages/About')),
    meta: { title: '关于', Icon: HelpCircleIcon },
  },
];

export default luckyRoutes;
