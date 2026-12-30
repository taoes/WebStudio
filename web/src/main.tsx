import React from 'react';
import ReactDOM from 'react-dom/client';
import { Provider } from 'react-redux';
import { BrowserRouter } from 'react-router-dom';
import store from 'modules/store';
import App from 'layouts/index';
import { ConfigProvider } from 'tdesign-react';
import zhCN from 'tdesign-react/es/locale/zh_CN';
import enUS from 'tdesign-react/es/locale/en_US';
import { I18nProvider, useI18n } from 'i18n';

import 'tdesign-react/es/style/index.css';

import './styles/index.less';

const env = import.meta.env.MODE || 'development';
const baseRouterName = env === 'site' ? '/starter/react/' : '';

// eslint-disable-next-line @typescript-eslint/no-non-null-assertion
const root = document.getElementById('app')!;

/**
 * 让 TDesign 组件自带的文案（分页、空数据、日期选择等）跟随界面语言。
 */
const TDesignLocale = ({ children }: { children: React.ReactNode }) => {
  const { locale } = useI18n();
  return <ConfigProvider globalConfig={locale === 'en-US' ? enUS : zhCN}>{children}</ConfigProvider>;
};

const renderApp = () => {
  ReactDOM.createRoot(root).render(
    <Provider store={store}>
      <I18nProvider>
        <TDesignLocale>
          <BrowserRouter basename={baseRouterName}>
            <App />
          </BrowserRouter>
        </TDesignLocale>
      </I18nProvider>
    </Provider>,
  );
};

renderApp();
