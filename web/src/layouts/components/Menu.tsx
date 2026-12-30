import React, { memo, useState } from 'react';
import classnames from 'classnames';
import { useNavigate, useLocation } from 'react-router-dom';
import { Menu, MenuValue } from 'tdesign-react';
import router, { IRouter } from 'router';
import { resolve } from 'utils/path';
import { useAppSelector } from 'modules/store';
import { selectGlobal } from 'modules/global';
import { useI18n } from 'i18n';
import MenuLogo from './MenuLogo';
import Style from './Menu.module.less';

const { SubMenu, MenuItem, HeadMenu } = Menu;

interface IMenuProps {
  showLogo?: boolean;
  showOperation?: boolean;
}

/**
 * 渲染菜单项。菜单文字在路由表中以中文保存，这里用传入的 translate 在渲染时翻译，
 * 以便切换语言后菜单立即更新。
 */
const renderMenuItems = (menu: IRouter[], translate: (key: string) => string, parentPath = '') => {
  const navigate = useNavigate();
  return menu.map((item) => {
    const { children, meta, path } = item;

    if (!meta || meta?.hidden === true) {
      // 无meta信息 或 hidden == true，路由不显示为菜单
      return null;
    }

    const { Icon, title: rawTitle, single } = meta;
    const title = translate(rawTitle ?? '');
    const routerPath = resolve(parentPath, path);

    if (!children || children.length === 0) {
      return (
        <MenuItem
          key={routerPath}
          value={routerPath}
          icon={Icon ? <Icon /> : undefined}
          onClick={() => navigate(routerPath)}
        >
          {title}
        </MenuItem>
      );
    }

    if (single && children?.length > 0) {
      const firstChild = children[0];
      if (firstChild?.meta && !firstChild?.meta?.hidden) {
        const singlePath = resolve(resolve(parentPath, path), firstChild.path);
        return (
          <MenuItem
            key={singlePath}
            value={singlePath}
            icon={Icon ? <Icon /> : undefined}
            onClick={() => navigate(singlePath)}
          >
            {title}
          </MenuItem>
        );
      }
    }

    return (
      <SubMenu key={routerPath} value={routerPath} title={title} icon={Icon ? <Icon /> : undefined}>
        {renderMenuItems(children, translate, routerPath)}
      </SubMenu>
    );
  });
};

/**
 * 菜单配色：用户在页面设置中选择的明亮/黑暗；未选择时跟随页面主题。
 */
const useMenuTheme = () => {
  const globalState = useAppSelector(selectGlobal);
  return globalState.menuTheme ?? globalState.theme;
};

/**
 * 顶部菜单
 */
export const HeaderMenu = memo(() => {
  const menuTheme = useMenuTheme();
  const { t } = useI18n();
  const location = useLocation();
  const [active, setActive] = useState<MenuValue>(location.pathname); // todo

  return (
    <HeadMenu
      expandType='popup'
      style={{ marginBottom: 20 }}
      value={active}
      theme={menuTheme}
      onChange={(v) => setActive(v)}
    >
      {renderMenuItems(router, t)}
    </HeadMenu>
  );
});

/**
 * 左侧菜单
 */
export default memo((props: IMenuProps) => {
  const location = useLocation();
  const globalState = useAppSelector(selectGlobal);
  const menuTheme = useMenuTheme();
  const { t } = useI18n();

  const { version } = globalState;
  const bottomText = globalState.collapsed ? version : `WebStudio ${version}`;

  return (
    <Menu
      width='232px'
      style={{ flexShrink: 0, height: '100%' }}
      className={classnames(Style.menuPanel2, menuTheme === 'dark' ? Style.menuDark : Style.menuLight)}
      value={location.pathname}
      theme={menuTheme}
      // 手风琴模式：同一时间只展开一个分组，展开新分组时自动收起其他分组
      expandMutex
      collapsed={globalState.collapsed}
      operations={props.showOperation ? <div className={Style.menuTip}>{bottomText}</div> : undefined}
      logo={props.showLogo ? <MenuLogo collapsed={globalState.collapsed} /> : undefined}
    >
      {renderMenuItems(router, t)}
    </Menu>
  );
});
