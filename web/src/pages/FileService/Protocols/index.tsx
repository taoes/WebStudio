import React, { memo } from 'react';
import { Alert, Card, Tabs } from 'tdesign-react';
import { useSearchParams } from 'react-router-dom';
import { useI18n } from 'i18n';
import styles from './index.module.less';
import Dlna from '../Dlna';
import Ftp from '../Ftp';
import WebDav from '../WebDav';

/** 协议标签页的取值，同时作为 URL 查询参数 `tab` 的值。 */
const TAB_VALUES = ['webdav', 'ftp', 'dlna', 'smb'] as const;
type TabValue = (typeof TAB_VALUES)[number];

/** 从 URL 读取标签页，未指定或取值非法时默认 WebDAV。 */
const parseTab = (value: string | null): TabValue =>
  TAB_VALUES.find((tab) => tab === value) ?? 'webdav';

/**
 * SMB 占位页：协议实现方式尚未确定，暂不提供功能。
 */
const SmbPlaceholder = memo(() => {
  const { t } = useI18n();
  return (
    <Card bordered={false}>
      <Alert theme='info' message={t('SMB 支持尚未实现，当前仅保留入口。')} />
    </Card>
  );
});

/**
 * 协议服务页面：WebDAV、FTP、DLNA 三个协议放在同一页的标签页中。
 * 当前标签通过 `?tab=` 同步到地址栏，刷新页面后保持不变。
 */
export default memo(() => {
  const { t } = useI18n();
  const [searchParams, setSearchParams] = useSearchParams();
  const active = parseTab(searchParams.get('tab'));

  const handleChange = (value: string | number) => {
    setSearchParams({ tab: String(value) }, { replace: true });
  };

  return (
    <Tabs className={styles.tabs} value={active} onChange={handleChange}>
      <Tabs.TabPanel value='webdav' label='WebDAV'>
        <WebDav />
      </Tabs.TabPanel>
      <Tabs.TabPanel value='ftp' label='FTP'>
        <Ftp />
      </Tabs.TabPanel>
      <Tabs.TabPanel value='dlna' label='DLNA'>
        <Dlna />
      </Tabs.TabPanel>
      <Tabs.TabPanel value='smb' label='SMB'>
        <SmbPlaceholder />
      </Tabs.TabPanel>
    </Tabs>
  );
});
