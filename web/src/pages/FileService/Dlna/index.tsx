import React, { memo, useEffect, useState } from 'react';
import { Alert, Button, Card, Checkbox, Input, InputNumber, MessagePlugin, Space, Switch, Tag } from 'tdesign-react';
import { DlnaSpec, DlnaStatus, saveDlna } from 'services/fileservice';
import { useI18n } from 'i18n';
import { Field, useFileServiceState, WarningsAlert } from '../shared';
import { SaveIcon } from 'tdesign-icons-react';

/** 端口是否在可设置范围内。 */
const validPort = (value: number) => Number.isInteger(value) && value >= 1024 && value <= 65535;

/**
 * DLNA 媒体服务设置页：开关、设备名称、HTTP 端口，以及要对外共享的共享目录（只读）。
 * DLNA 协议没有登录认证，页面提示仅在可信局域网中开启。
 */
export default memo(() => {
  const { t } = useI18n();
  const { state, reload } = useFileServiceState();
  const [form, setForm] = useState<DlnaSpec>({ enabled: false, port: 8200, friendlyName: 'WebStudio', mountIds: [] });
  const [status, setStatus] = useState<DlnaStatus | null>(null);
  const [saving, setSaving] = useState(false);

  // 首次加载或状态刷新后，把服务端的设置回填到表单。
  useEffect(() => {
    if (state?.dlna) {
      const { enabled, port, friendlyName, mountIds } = state.dlna;
      setForm({ enabled, port, friendlyName, mountIds });
      setStatus(state.dlna);
    }
  }, [state]);

  const patch = (changes: Partial<DlnaSpec>) => setForm((prev) => ({ ...prev, ...changes }));

  const handleSave = async () => {
    const friendlyName = form.friendlyName.trim();
    if (!friendlyName || friendlyName.length > 64) {
      MessagePlugin.warning(t('设备名称需为 1-64 个字符'));
      return;
    }
    if (!validPort(form.port)) {
      MessagePlugin.warning(t('端口范围为 1024-65535'));
      return;
    }
    setSaving(true);
    try {
      const result = await saveDlna({ ...form, friendlyName });
      setStatus(result.dlna);
      MessagePlugin.success(t('DLNA 设置已保存'));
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

  // 后端版本过旧（响应中没有 dlna 字段）时给出明确提示，而不是页面崩溃。
  if (!state.dlna) {
    return (
      <Card bordered={false}>
        <Alert
          theme='warning'
          message={t('后端未返回 DLNA 设置，当前运行的 WebStudio 服务版本可能较旧。请重新编译并重启后端，然后刷新页面。')}
        />
      </Card>
    );
  }

  // 状态由 useEffect 回填，首帧可能为空，此时只显示加载中。
  if (!status) {
    return <Card bordered={false}>{t('正在加载设置…')}</Card>;
  }

  const mountOptions = state.mounts.map((mount) => ({ label: `${mount.name}（${mount.path}）`, value: mount.id }));

  return (
    <>
      <WarningsAlert warnings={state.warnings} />
      <Card bordered={false}>
        <Alert
          theme='warning'
          style={{ marginBottom: 16 }}
          message={t('默认关闭。DLNA 没有登录认证，局域网内任何设备都可以浏览并播放下方选中的目录，请只在可信网络中开启。共享内容只读。')}
        />
        <Field label={t('启用')}>
          <Switch value={form.enabled} onChange={(value) => patch({ enabled: value })} />
        </Field>
        <Field label={t('设备名称')} hint={t('电视或播放器上显示的名称')}>
          <Input style={{ width: 240 }} value={form.friendlyName} maxlength={64} onChange={(value) => patch({ friendlyName: String(value) })} />
        </Field>
        <Field label={t('HTTP 端口')} hint={t('建议范围 1024-65535，缺省 8200')}>
          <InputNumber style={{ width: 240 }} min={1024} max={65535} value={form.port} onChange={(value) => patch({ port: Number(value) || 0 })} />
        </Field>
        <Field label={t('共享目录')} hint={t('勾选后才会对外提供；修改目录列表后需要保存')}>
          {mountOptions.length > 0 ? (
            <Checkbox.Group value={form.mountIds} options={mountOptions} onChange={(value) => patch({ mountIds: value as string[] })} />
          ) : (
            <span style={{ color: 'var(--td-text-color-secondary)', fontSize: 12 }}>{t('暂无共享目录，请先在「共享目录」中添加')}</span>
          )}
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
            {status.error && <span style={{ color: 'var(--td-error-color)', fontSize: 12 }}>{status.error}</span>}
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
