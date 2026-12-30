import { memo, useEffect, useState } from 'react';
import { Button, Card, MessagePlugin, Space, Switch } from 'tdesign-react';
import { DdnsSettings, getSettings, saveSettings } from 'services/ddns';
import Field from '../Field';
import Style from '../ddns.module.less';

/**
 * 动态域名全局设置页。目前只有全局 Webhook 开关：关闭时所有任务的 Webhook 都不会发送，
 * 与各任务内部的 Webhook 设置相互独立。
 */
export default memo(() => {
  const [settings, setSettings] = useState<DdnsSettings | null>(null);
  const [saving, setSaving] = useState(false);

  // 进入页面时读取一次当前设置。
  useEffect(() => {
    getSettings()
      .then(setSettings)
      .catch((err: unknown) => MessagePlugin.error(err instanceof Error ? err.message : '读取设置失败'));
  }, []);

  /** 保存设置。 */
  const handleSave = async () => {
    if (!settings) {
      return;
    }
    setSaving(true);
    try {
      const saved = await saveSettings(settings);
      setSettings(saved);
      MessagePlugin.success('设置已保存');
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : '保存失败');
    } finally {
      setSaving(false);
    }
  };

  return (
    <div className={Style.page}>
      <Card title="动态域名设置" headerBordered>
        {settings && (
          <>
            <Field label="全局 Webhook" hint="关闭后，所有任务的 Webhook 都不会发送；各任务的 Webhook 设置保持不变">
              <Switch
                value={settings.webhook_enabled}
                onChange={(value) => setSettings({ ...settings, webhook_enabled: Boolean(value) })}
              />
            </Field>
            <Space>
              <Button theme="primary" loading={saving} onClick={handleSave}>
                保存修改
              </Button>
            </Space>
          </>
        )}
      </Card>
    </div>
  );
});
