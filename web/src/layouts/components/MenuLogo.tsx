import React, { memo } from 'react';
import { useNavigate } from 'react-router-dom';
import { useI18n } from 'i18n';
import Style from './Menu.module.less';

interface IProps {
  collapsed?: boolean;
}

/**
 * 侧边栏 Logo：展开时显示标识 + 名称，收起时只显示标识。点击回到首页。
 * 标识为自绘字母图形，不使用第三方品牌素材。
 */
export default memo((props: IProps) => {
  const navigate = useNavigate();
  const { t } = useI18n();

  const mark = (
    <svg width="28" height="28" viewBox="0 0 28 28" aria-hidden="true">
      <defs>
        <linearGradient id="menu-logo-gradient" x1="0" y1="0" x2="1" y2="1">
          <stop offset="0" stopColor="#0052d9" />
          <stop offset="1" stopColor="#2bb8a8" />
        </linearGradient>
      </defs>
      <rect width="28" height="28" rx="7" fill="url(#menu-logo-gradient)" />
      <text x="14" y="19.5" textAnchor="middle" fontSize="15" fontWeight="700" fill="#ffffff">
        W
      </text>
    </svg>
  );

  return (
    <div className={Style.menuLogo} onClick={() => navigate('/')}>
      {props.collapsed ? (
        mark
      ) : (
        <span className={Style.logoWrap}>
          {mark}
          <span className={Style.logoText}>
            <span className={Style.logoTitle}>WebStudio</span>
            {/* 灰色 slogan：点明产品的两个特色，速度与安全（安全指访问控制，不是传输加密） */}
            <span className={Style.logoSlogan}>{t('极速服务，安全护航')}</span>
          </span>
        </span>
      )}
    </div>
  );
});
