import React, { memo, useEffect, useState } from 'react';
import { Alert, Button, Card, Input, InputNumber, MessagePlugin, Space, Switch, Tag } from 'tdesign-react';
import { saveWebDav, WebDavSpec, WebDavStatus } from 'services/fileservice';
import { useI18n } from 'i18n';
import { Field, useFileServiceState, WarningsAlert } from '../shared';
import { SaveIcon } from 'tdesign-icons-react';

/** 监听 IP 的粗略校验：IPv4 或包含冒号的 IPv6 文本；具体合法性由服务端确认。 */
const LOOKS_LIKE_IP = /^(\d{1,3}\.){3}\d{1,3}$|^[0-9a-fA-F:]+$/;

/**
 * WebDAV 设置页：开关、监听地址与端口，以及当前运行状态。
 * 默认关闭；公网访问请务必通过 HTTPS 反向代理使用，避免账号与文件明文传输。
 */
export default memo(() => {
  const { t } = useI18n();
  const { state, reload } = useFileServiceState();
  const [form, setForm] = useState<WebDavSpec>({ enabled: false, listenIp: '0.0.0.0', port: 5005 });
  const [status, setStatus] = useState<WebDavStatus | null>(null);
  const [saving, setSaving] = useState(false);

  // 首次加载或状态刷新后，把服务端的设置回填到表单。
  useEffect(() => {
    if (state) {
      const { enabled, listenIp, port } = state.webdav;
      setForm({ enabled, listenIp, port });
      setStatus(state.webdav);
    }
  }, [state]);

  const patch = (changes: Partial<WebDavSpec>) => setForm((prev) => ({ ...prev, ...changes }));

  const handleSave = async () => {
    const listenIp = form.listenIp.trim();
    if (!LOOKS_LIKE_IP.test(listenIp)) {
      MessagePlugin.warning(t('监听 IP 格式不正确，例如 0.0.0.0'));
      return;
    }
    if (!Number.isInteger(form.port) || form.port < 1024 || form.port > 65535) {
      MessagePlugin.warning(t('端口范围为 1024-65535'));
      return;
    }
    setSaving(true);
    try {
      const result = await saveWebDav({ ...form, listenIp });
      setStatus(result.webdav);
      MessagePlugin.success(t('WebDAV 设置已保存'));
      await reload();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('保存设置失败'));
    } finally {
      setSaving(false);
    }
  };

  if (!state || !status) {
    return <Card bordered={false}>{t('正在加载设置…')}</Card>;
  }

  return (
    <>
      <WarningsAlert warnings={state.warnings} />
      <Card bordered={false}>
        <Alert
          theme='info'
          style={{ marginBottom: 16 }}
          message={t('默认关闭。WebDAV 使用文件服务用户的账号与共享目录授权登录；公网访问请通过 HTTPS 反向代理，避免密码明文传输。')}
        />
        <Field label={t('启用')}>
          <Switch value={form.enabled} onChange={(value) => patch({ enabled: value })} />
        </Field>
        <Field label={t('监听 IP')} hint={t('0.0.0.0 表示全部地址；没有特殊需求无需修改')}>
          <Input style={{ width: 240 }} value={form.listenIp} placeholder='0.0.0.0' onChange={(value) => patch({ listenIp: String(value) })} />
        </Field>
        <Field label={t('端口')} hint={t('建议范围 1024-65535')}>
          <InputNumber
            style={{ width: 240 }}
            min={1024}
            max={65535}
            value={form.port}
            onChange={(value) => patch({ port: Number(value) || 0 })}
          />
        </Field>
        <Field label={t('运行状态')}>
          <Space size={8} align='center'>
            {status.running ? (
              <Tag theme='success' variant='light'>
                {t('运行中')} {status.addr ? `· ${status.addr}` : ''}
              </Tag>
            ) : (
              <Tag theme='default' variant='light'>
                {t('未启动')}
              </Tag>
            )}
            {status.error && (
              <span style={{ color: 'var(--td-error-color)', fontSize: 12 }}>{status.error}</span>
            )}
          </Space>
        </Field>
        <Space style={{ marginTop: 16 }}>
          <Button icon={<SaveIcon />} theme='primary' loading={saving} onClick={handleSave}>
            {t('保存修改')}
          </Button>
        </Space>
      </Card>
    </>
  );
});
