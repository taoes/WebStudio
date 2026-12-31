import React, { memo, useEffect, useState } from 'react';
import { Alert, Button, Card, MessagePlugin, Radio, Space } from 'tdesign-react';
import { IpAccessMode, setIpAccessMode } from 'services/ipaccess';
import { useI18n } from 'i18n';
import Field from '../../Field';
import { useIpAccess } from '../shared';
import { SaveIcon } from 'tdesign-icons-react';

/**
 * IP 访问管理的「访问设置」页：选择访问模式（关闭 / 白名单 / 黑名单）并展示当前访问 IP。
 * 服务端会校验设置，避免把当前 IP 锁在门外，校验失败时直接展示服务端返回的原因。
 */
export default memo(() => {
  const { t } = useI18n();
  const { state, reload } = useIpAccess();
  const [mode, setMode] = useState<IpAccessMode>('off');
  const [saving, setSaving] = useState(false);

  // 服务端数据到达或刷新后，把当前模式回填到表单。
  useEffect(() => {
    if (state) {
      setMode(state.mode);
    }
  }, [state]);

  /** 保存访问模式，成功后刷新状态。 */
  const handleSave = async () => {
    setSaving(true);
    try {
      await setIpAccessMode(mode);
      MessagePlugin.success(t('访问设置已保存'));
      await reload();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('保存设置失败'));
    } finally {
      setSaving(false);
    }
  };

  if (!state) {
    return <Card bordered={false}>{t('正在加载设置…')}</Card>;
  }

  return (
    <Card bordered title={t('访问设置')}>
      <Alert
        theme='info'
        style={{ marginBottom: 16 }}
        message={t(
          '限制可以访问 WebStudio 服务的客户端 IP。服务端始终放行回环地址（127.0.0.0/8、::1），避免锁死本机。',
        )}
      />
      <Field
        label={t('访问模式')}
        hint={
          <div style={{ display: 'flex', flexDirection: 'column', gap: 4 }}>
            <span>{t('白名单模式：只有白名单内的 IP 可以访问本服务')}</span>
            <span>{t('黑名单模式：黑名单内的 IP 被拒绝访问本服务')}</span>
          </div>
        }
      >
        <Radio.Group value={mode} onChange={(value) => setMode(value as IpAccessMode)}>
          <Radio value='off'>{t('关闭')}</Radio>
          <Radio value='whitelist'>{t('白名单模式')}</Radio>
          <Radio value='blacklist'>{t('黑名单模式')}</Radio>
        </Radio.Group>
      </Field>
      <Field label={t('当前访问 IP')}>
        <span>{state.clientIp || '-'}</span>
      </Field>
      <Alert
        theme='warning'
        style={{ marginBottom: 16 }}
        message={t('切换为白名单前请确认当前 IP 已在白名单中，否则会被拒之门外。')}
      />
      <Space>
        <Button icon={<SaveIcon />} theme='primary' loading={saving} disabled={mode === state.mode} onClick={handleSave}>
          {t('保存修改')}
        </Button>
      </Space>
    </Card>
  );
});
