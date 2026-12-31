import React, { memo, useEffect, useState } from 'react';
import { Alert, Button, Card, Input, InputNumber, MessagePlugin, Select, Space, Switch, Tag } from 'tdesign-react';
import { FtpSpec, FtpStatus, saveFtp } from 'services/fileservice';
import { useI18n } from 'i18n';
import { Field, useFileServiceState, WarningsAlert } from '../shared';
import { SaveIcon } from 'tdesign-icons-react';

/** 服务类型选项。 */
const IP_VERSION_OPTIONS = [
  { label: 'IPv4 & IPv6', value: 'dual' },
  { label: 'IPv4', value: 'ipv4' },
  { label: 'IPv6', value: 'ipv6' },
];

/** IPv4 文本的粗略校验；合法性以服务端为准。 */
const LOOKS_LIKE_IPV4 = /^(\d{1,3}\.){3}\d{1,3}$/;

/** 端口是否在可设置范围内。 */
const validPort = (value: number) => Number.isInteger(value) && value >= 1024 && value <= 65535;

/**
 * FTP 服务设置页：开关、服务类型、控制端口、被动端口段、防火墙自动放行，
 * 更多参数（被动模式对外地址）折叠在“显示更多设置参数”里。
 * 账号与共享目录授权沿用文件服务的用户列表。
 */
export default memo(() => {
  const { t } = useI18n();
  const { state, reload } = useFileServiceState();
  const [form, setForm] = useState<FtpSpec>({
    enabled: false,
    ipVersion: 'dual',
    port: 12121,
    passiveStart: 12122,
    passiveEnd: 12132,
    firewallAutoOpen: false,
    passiveHost: '',
  });
  const [status, setStatus] = useState<FtpStatus | null>(null);
  const [showMore, setShowMore] = useState(false);
  const [saving, setSaving] = useState(false);

  // 首次加载或状态刷新后，把服务端的设置回填到表单。
  useEffect(() => {
    if (state?.ftp) {
      const { enabled, ipVersion, port, passiveStart, passiveEnd, firewallAutoOpen, passiveHost } = state.ftp;
      setForm({ enabled, ipVersion, port, passiveStart, passiveEnd, firewallAutoOpen, passiveHost });
      setStatus(state.ftp);
    }
  }, [state]);

  const patch = (changes: Partial<FtpSpec>) => setForm((prev) => ({ ...prev, ...changes }));

  const handleSave = async () => {
    if (!validPort(form.port) || !validPort(form.passiveStart) || !validPort(form.passiveEnd)) {
      MessagePlugin.warning(t('端口范围为 1024-65535'));
      return;
    }
    if (form.passiveEnd < form.passiveStart) {
      MessagePlugin.warning(t('被动模式结束端口不能小于起始端口'));
      return;
    }
    if (form.port >= form.passiveStart && form.port <= form.passiveEnd) {
      MessagePlugin.warning(t('控制端口不能位于被动模式端口段内'));
      return;
    }
    const passiveHost = form.passiveHost.trim();
    if (passiveHost && !LOOKS_LIKE_IPV4.test(passiveHost)) {
      MessagePlugin.warning(t('被动模式对外地址需为 IPv4 地址，或留空'));
      return;
    }
    setSaving(true);
    try {
      const result = await saveFtp({ ...form, passiveHost });
      setStatus(result.ftp);
      MessagePlugin.success(t('FTP 设置已保存'));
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

  // 后端版本过旧（响应中没有 ftp 字段）时给出明确提示，而不是页面崩溃。
  if (!state.ftp) {
    return (
      <Card bordered={false}>
        <Alert
          theme='warning'
          message={t('后端未返回 FTP 设置，当前运行的 WebStudio 服务版本可能较旧。请重新编译并重启后端，然后刷新页面。')}
        />
      </Card>
    );
  }

  // 状态由 useEffect 回填，首帧可能为空，此时只显示加载中。
  if (!status) {
    return <Card bordered={false}>{t('正在加载设置…')}</Card>;
  }

  return (
    <>
      <WarningsAlert warnings={state.warnings} />
      <Card bordered={false}>
        <Alert
          theme='info'
          style={{ marginBottom: 16 }}
          message={t('默认关闭。FTP 使用文件服务用户的账号与共享目录授权登录，密码以明文传输，公网请优先使用 WebDAV over HTTPS。')}
        />
        <Field label={t('FTP 服务开关')}>
          <Switch value={form.enabled} onChange={(value) => patch({ enabled: value })} />
        </Field>
        <Field label={t('服务类型')}>
          <Select style={{ width: 240 }} value={form.ipVersion} options={IP_VERSION_OPTIONS} onChange={(value) => patch({ ipVersion: String(value) as FtpSpec['ipVersion'] })} />
        </Field>
        <Field label={t('监听端口')} hint={t('建议端口设置范围(1024-65535)')}>
          <InputNumber style={{ width: 240 }} min={1024} max={65535} value={form.port} onChange={(value) => patch({ port: Number(value) || 0 })} />
        </Field>
        <Field label={t('被动模式起始端口')} hint={t('建议端口设置范围(1024-65535)')}>
          <InputNumber style={{ width: 240 }} min={1024} max={65535} value={form.passiveStart} onChange={(value) => patch({ passiveStart: Number(value) || 0 })} />
        </Field>
        <Field label={t('被动模式终止端口')} hint={t('建议端口设置范围(1024-65535)')}>
          <InputNumber style={{ width: 240 }} min={1024} max={65535} value={form.passiveEnd} onChange={(value) => patch({ passiveEnd: Number(value) || 0 })} />
        </Field>
        <Field label={t('防火墙自动放行')} hint={t('仅支持 Linux iptables / ip6tables 环境；如未能成功放行请手动操作')}>
          <Switch value={form.firewallAutoOpen} onChange={(value) => patch({ firewallAutoOpen: value })} />
        </Field>
        <Field label={t('显示更多设置参数')}>
          <Switch value={showMore} onChange={(value) => setShowMore(value)} />
        </Field>
        {showMore && (
          <Field label={t('被动模式对外地址')} hint={t('NAT 或多网卡时填写对外 IPv4 地址；留空使用控制连接的本地地址')}>
            <Input style={{ width: 240 }} value={form.passiveHost} placeholder={t('留空')} onChange={(value) => patch({ passiveHost: String(value) })} />
          </Field>
        )}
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
        {form.firewallAutoOpen && (
          <Field label={t('防火墙状态')}>
            <Space size={8} align='center'>
              {status.firewallOpen ? (
                <Tag theme='success' variant='light'>
                  {t('已放行')}
                </Tag>
              ) : (
                <Tag theme='default' variant='light'>
                  {t('未放行')}
                </Tag>
              )}
              {status.firewallError && <span style={{ color: 'var(--td-warning-color)', fontSize: 12 }}>{status.firewallError}</span>}
            </Space>
          </Field>
        )}
        <Space style={{ marginTop: 16 }}>
          <Button icon={<SaveIcon />} theme='primary' loading={saving} onClick={handleSave}>
            {t('保存修改')}
          </Button>
        </Space>
      </Card>
    </>
  );
});
