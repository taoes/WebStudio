import React, { memo } from 'react';
import { Card, Row, Col, Radio, Switch } from 'tdesign-react';
import { useAppDispatch, useAppSelector } from 'modules/store';
import {
  selectGlobal,
  toggleShowHeader,
  toggleShowBreadcrumbs,
  toggleShowFooter,
  switchTheme,
  switchColor,
  switchLayout,
  switchMenuTheme,
  openSystemTheme,
  ELayout,
} from 'modules/global';
import { ETheme } from 'types/index.d';
import { useI18n } from 'i18n';
import RadioColor from './RadioColor';
import RadioRect from './RadioRect';

import Light from 'assets/svg/assets-setting-light.svg?component';
import Dark from 'assets/svg/assets-setting-dark.svg?component';
import System from 'assets/svg/assets-setting-auto.svg?component';

import Style from './index.module.less';

/**
 * 页面配置按功能分为多个独立卡片（主题模式、菜单主题、主题色、导航布局、元素开关），
 * 由设置页分别组合展示，避免所有选项挤在同一个区块里。
 */

enum ESettingTheme {
  system,
}

/**
 * 菜单配色的选项。'follow' 表示跟随页面主题（store 中为 null）。
 */
const MENU_FOLLOW = 'follow';

const layoutList = [
  {
    value: ELayout.side,
    image: 'https://tdesign.gtimg.com/starter/setting/side.png',
  },
  {
    value: ELayout.top,
    image: 'https://tdesign.gtimg.com/starter/setting/top.png',
  },
  {
    value: ELayout.mix,
    image: 'https://tdesign.gtimg.com/starter/setting/mix.png',
  },
];

/** 主题模式卡片：明亮 / 黑暗 / 跟随系统。 */
export const ThemeModeSection = memo(() => {
  const dispatch = useAppDispatch();
  const globalState = useAppSelector(selectGlobal);
  const { t } = useI18n();

  // 主题模式选项的名称需要随语言变化，因此在渲染时生成
  const themeList = [
    {
      value: ETheme.light,
      image: <Light />,
      name: t('明亮'),
    },
    {
      value: ETheme.dark,
      image: <Dark />,
      name: t('黑暗'),
    },
    {
      value: ESettingTheme.system,
      image: <System />,
      name: t('跟随系统'),
    },
  ];

  const handleThemeSwitch = (value: any) => {
    if (value === ESettingTheme.system) {
      dispatch(openSystemTheme());
    } else {
      dispatch(switchTheme(value));
      dispatch(switchColor(globalState.color));
    }
  };

  return (
    <Card title={t('主题模式')} bordered>
      <RadioRect
        defaultValue={globalState.systemTheme ? ESettingTheme.system : globalState.theme}
        onChange={handleThemeSwitch}
        options={themeList}
      />
    </Card>
  );
});

/** 菜单主题卡片：跟随主题 / 明亮 / 黑暗。 */
export const MenuThemeSection = memo(() => {
  const dispatch = useAppDispatch();
  const globalState = useAppSelector(selectGlobal);
  const { t } = useI18n();

  // 只接受明亮/黑暗，其余取值（含 null）都视为跟随页面主题
  const handleMenuThemeSwitch = (value: unknown) => {
    dispatch(switchMenuTheme(value === ETheme.light || value === ETheme.dark ? value : null));
  };

  return (
    <Card title={t('菜单主题')} bordered>
      <Radio.Group
        variant='default-filled'
        value={globalState.menuTheme ?? MENU_FOLLOW}
        onChange={(value) => handleMenuThemeSwitch(value === MENU_FOLLOW ? null : value)}
      >
        <Radio.Button value={MENU_FOLLOW}>{t('跟随主题')}</Radio.Button>
        <Radio.Button value={ETheme.light}>{t('明亮')}</Radio.Button>
        <Radio.Button value={ETheme.dark}>{t('黑暗')}</Radio.Button>
      </Radio.Group>
    </Card>
  );
});

/** 主题色卡片。 */
export const ColorSection = memo(() => {
  const dispatch = useAppDispatch();
  const globalState = useAppSelector(selectGlobal);
  const { t } = useI18n();

  return (
    <Card title={t('主题色')} bordered>
      <RadioColor defaultValue={globalState.color} onChange={(value) => dispatch(switchColor(value))} />
    </Card>
  );
});

/** 导航布局卡片：侧边 / 顶部 / 混合。 */
export const LayoutSection = memo(() => {
  const dispatch = useAppDispatch();
  const globalState = useAppSelector(selectGlobal);
  const { t } = useI18n();

  return (
    <Card title={t('导航布局')} bordered>
      <RadioRect
        defaultValue={globalState.layout}
        onChange={(value) => dispatch(switchLayout(value))}
        options={layoutList}
      />
    </Card>
  );
});

/** 元素开关卡片：Header、Breadcrumbs、Footer 的显示开关。 */
export const ElementSwitchSection = memo(() => {
  const dispatch = useAppDispatch();
  const globalState = useAppSelector(selectGlobal);
  const { t } = useI18n();

  return (
    <Card title={t('元素开关')} bordered>
      <Row justify='space-between'>
        <Col>
          <div className={Style.settingSubTitle}>{t('显示 Header')}</div>
        </Col>
        <Col>
          <Switch size='large' value={globalState.showHeader} onChange={() => dispatch(toggleShowHeader())} />
        </Col>
      </Row>

      <Row justify='space-between'>
        <Col>
          <div className={Style.settingSubTitle}>{t('显示 Breadcrumbs')}</div>
        </Col>
        <Col>
          <Switch size='large' value={globalState.showBreadcrumbs} onChange={() => dispatch(toggleShowBreadcrumbs())} />
        </Col>
      </Row>

      <Row justify='space-between'>
        <Col>
          <div className={Style.settingSubTitle}>{t('显示 Footer')}</div>
        </Col>
        <Col>
          <Switch size='large' value={globalState.showFooter} onChange={() => dispatch(toggleShowFooter())} />
        </Col>
      </Row>
    </Card>
  );
});
