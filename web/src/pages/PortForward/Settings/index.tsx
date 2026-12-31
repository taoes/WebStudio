import React, { memo, useEffect, useState } from 'react';
import { Button, Card, Divider, InputNumber, MessagePlugin, Space, Switch } from 'tdesign-react';
import { getSettings, saveSettings, Settings } from 'services/portforward';
import { useI18n } from 'i18n';
import { SaveIcon } from 'tdesign-icons-react';

/**
 * 端口转发设置页：全局开关、全局数量与连接上限、单 IP 限制。
 * 保存后立即对新连接生效，无需重启规则。
 */
export default memo(() => {
  const { t } = useI18n();
  const [settings, setSettings] = useState<Settings | null>(null);
  const [saving, setSaving] = useState(false);

  useEffect(() => {
    getSettings()
      .then(setSettings)
      .catch((err: Error) => MessagePlugin.error(err.message));
  }, []);

  /** 局部更新设置项。 */
  const patch = (changes: Partial<Settings>) => setSettings((prev) => (prev ? { ...prev, ...changes } : prev));

  const handleSave = async () => {
    if (!settings) {
      return;
    }
    setSaving(true);
    try {
      const saved = await saveSettings(settings);
      setSettings(saved);
      MessagePlugin.success(t('设置已保存'));
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('保存设置失败'));
    } finally {
      setSaving(false);
    }
  };

  if (!settings) {
    return <Card bordered>{t('正在加载设置…')}</Card>;
  }

  return (
    <Card bordered title={t('端口转发设置')}>
      <Row label={t('全局开关')} hint={t('关闭后所有端口转发规则都会失效')}>
        <Switch value={settings.enabled} onChange={(value) => patch({ enabled: value })} />
      </Row>
      <Row label={t('全局端口转发数量限制')} hint={t('范围 1-1024')}>
        <InputNumber
          value={settings.max_listeners}
          min={1}
          max={1024}
          onChange={(value) => patch({ max_listeners: Number(value) || 1 })}
        />
      </Row>
      <Row label={t('全局 TCP 最大并发连接数')} hint={t('范围 1-4096')}>
        <InputNumber
          value={settings.max_tcp_connections}
          min={1}
          max={4096}
          onChange={(value) => patch({ max_tcp_connections: Number(value) || 1 })}
        />
      </Row>
      <Row label={t('全局 UDP 最大会话数')} hint={t('范围 1-1024')}>
        <InputNumber
          value={settings.max_udp_sessions}
          min={1}
          max={1024}
          onChange={(value) => patch({ max_udp_sessions: Number(value) || 1 })}
        />
      </Row>

      <Divider align='left'>{t('全局单 IP 限制')}</Divider>
      <Row label={t('单 IP TCP 并发连接数限制')}>
        <Switch value={settings.per_ip_limit_enabled} onChange={(value) => patch({ per_ip_limit_enabled: value })} />
      </Row>
      <Row label={t('单 IP 最大并发连接数')} hint={t('范围 1-512，仅在开启限制时生效')}>
        <InputNumber
          value={settings.per_ip_max_connections}
          min={1}
          max={512}
          disabled={!settings.per_ip_limit_enabled}
          onChange={(value) => patch({ per_ip_max_connections: Number(value) || 1 })}
        />
      </Row>

      <Space style={{ marginTop: 16 }}>
        <Button icon={<SaveIcon />} theme='primary' loading={saving} onClick={handleSave}>
          {t('保存修改')}
        </Button>
      </Space>
    </Card>
  );
});

/** 设置页的一行：左侧标签，右侧控件，可选提示文字位于标签下方。 */
function Row({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div style={{ display: 'flex', alignItems: 'flex-start', marginBottom: 16 }}>
      <div style={{ width: 220, flexShrink: 0, paddingTop: 6 }}>
        <div>{label}</div>
        {hint && <div style={{ fontSize: 12, color: 'var(--td-text-color-placeholder)' }}>{hint}</div>}
      </div>
      <div>{children}</div>
    </div>
  );
}
