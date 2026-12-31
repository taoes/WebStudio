import React, { useEffect, useState } from 'react';
import { Button, Dialog, Input, InputNumber, MessagePlugin, Radio, Switch, Textarea } from 'tdesign-react';
import {
  checkWebTerminalConnection,
  createWebTerminalConnection,
  updateWebTerminalConnection,
  WebTerminalAuthMethod,
  WebTerminalCheckReport,
  WebTerminalConnection,
  WebTerminalConnectionSpec,
  WebTerminalKind,
} from 'services/webterminal';
import { useI18n } from 'i18n';
import Field from '../Field';
import CheckResult from './CheckResult';

/** 名称最多字符数，与服务端 `MAX_NAME_CHARS` 一致。 */
const NAME_MAX_LENGTH = 32;
/** 端口取值范围。 */
const PORT_MIN = 1;
const PORT_MAX = 65535;
/** SSH 保活间隔取值范围（秒），0 表示关闭。 */
const KEEPALIVE_MAX = 3600;
/** 各类型的缺省端口，与服务端 `DEFAULT_SSH_PORT`、`DEFAULT_TELNET_PORT` 一致。 */
const DEFAULT_PORTS: Record<WebTerminalKind, number> = { local: 0, ssh: 22, telnet: 23 };

interface ConnectionFormProps {
  /** 是否显示弹窗。 */
  visible: boolean;
  /** 编辑的连接；为 undefined 时表示新增。 */
  connection?: WebTerminalConnection;
  /** 关闭弹窗（取消或保存成功后调用）。 */
  onClose: () => void;
  /** 保存成功后回调，父组件据此刷新列表。 */
  onSaved: () => void;
}

/**
 * 新增或编辑终端连接的弹窗。
 *
 * 编辑时已保存的密码、私钥、口令不会回填：输入框留空即保持不变，界面只提示“已保存”。
 * 字段按连接类型显示：本机终端只需要 shell 路径；SSH 需要地址、用户名与认证信息；Telnet 只需要地址与端口。
 */
export default function ConnectionForm({ visible, connection, onClose, onSaved }: ConnectionFormProps) {
  const { t } = useI18n();
  const isEdit = Boolean(connection);
  const [kind, setKind] = useState<WebTerminalKind>('ssh');
  const [name, setName] = useState('');
  const [host, setHost] = useState('');
  const [port, setPort] = useState<number | undefined>(DEFAULT_PORTS.ssh);
  const [username, setUsername] = useState('');
  const [authMethod, setAuthMethod] = useState<WebTerminalAuthMethod>('password');
  const [password, setPassword] = useState('');
  const [privateKey, setPrivateKey] = useState('');
  const [passphrase, setPassphrase] = useState('');
  const [shell, setShell] = useState('');
  const [testCommand, setTestCommand] = useState('');
  const [keepaliveSecs, setKeepaliveSecs] = useState<number | undefined>(30);
  const [keepaliveOn, setKeepaliveOn] = useState(true);
  const [submitting, setSubmitting] = useState(false);
  const [checking, setChecking] = useState(false);
  const [checkReport, setCheckReport] = useState<WebTerminalCheckReport | undefined>(undefined);

  // 每次打开时用当前连接回填；新增时恢复缺省值。
  useEffect(() => {
    if (!visible) {
      return;
    }
    setKind(connection?.kind ?? 'ssh');
    setName(connection?.name ?? '');
    setHost(connection?.host ?? '');
    setPort(connection ? connection.port : DEFAULT_PORTS.ssh);
    setUsername(connection?.username ?? '');
    setAuthMethod(connection?.authMethod ?? 'password');
    setPassword('');
    setPrivateKey('');
    setPassphrase('');
    setShell(connection?.shell ?? '');
    setTestCommand(connection?.testCommand ?? '');
    setKeepaliveSecs(connection ? connection.keepaliveSecs : 30);
    setKeepaliveOn(connection ? connection.keepaliveSecs > 0 : true);
    setCheckReport(undefined);
  }, [visible, connection]);

  /** 切换连接类型时把端口换成该类型的缺省端口，避免 SSH 的 22 被带到 Telnet 上。 */
  const changeKind = (next: WebTerminalKind) => {
    setKind(next);
    setPort(DEFAULT_PORTS[next] || undefined);
  };

  /** 把表单转换为请求参数；明显不合法的输入在这里提示，其余交给服务端校验。 */
  const buildSpec = (): WebTerminalConnectionSpec | undefined => {
    if (name.trim().length > NAME_MAX_LENGTH) {
      MessagePlugin.warning(t('连接名称不能超过 {max} 个字符', { max: NAME_MAX_LENGTH }));
      return undefined;
    }
    const isSsh = kind === 'ssh';
    const isLocal = kind === 'local';
    const isTelnet = kind === 'telnet';
    if (!isLocal && !host.trim()) {
      MessagePlugin.warning(t('请填写主机地址'));
      return undefined;
    }
    if (!isLocal && (port === undefined || port < PORT_MIN || port > PORT_MAX)) {
      MessagePlugin.warning(t('端口必须在 {min} 到 {max} 之间', { min: PORT_MIN, max: PORT_MAX }));
      return undefined;
    }
    if (isSsh && !username.trim()) {
      MessagePlugin.warning(t('请填写用户名'));
      return undefined;
    }
    // 关闭保活时发送 0；开启但留空时使用缺省值 30。
    const keepalive = keepaliveOn ? keepaliveSecs ?? 30 : 0;
    return {
      name: name.trim(),
      kind,
      host: isLocal ? '' : host.trim(),
      port: isLocal ? undefined : port,
      username: isSsh ? username.trim() : '',
      authMethod: isSsh ? authMethod : 'password',
      // 空值不传，服务端据此保持已保存的密码、私钥与口令不变。
      password: isSsh && authMethod === 'password' && password ? password : undefined,
      privateKey: isSsh && authMethod === 'private_key' && privateKey.trim() ? privateKey : undefined,
      passphrase: isSsh && authMethod === 'private_key' && passphrase ? passphrase : undefined,
      shell: isLocal ? shell.trim() : '',
      keepaliveSecs: isSsh ? keepalive : undefined,
      // Telnet 无法非交互执行命令，不提交测试命令。
      testCommand: isTelnet ? '' : testCommand.trim(),
    };
  };

  /** 按当前表单内容检查联通性，不保存。编辑中的连接带上 id，留空的敏感字段沿用已保存的值。 */
  const handleCheck = async () => {
    const spec = buildSpec();
    if (!spec) {
      return;
    }
    setChecking(true);
    setCheckReport(undefined);
    try {
      setCheckReport(await checkWebTerminalConnection(spec, connection?.id));
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('检查失败'));
    } finally {
      setChecking(false);
    }
  };

  /** 校验并保存。 */
  const handleSubmit = async () => {
    const spec = buildSpec();
    if (!spec) {
      return;
    }
    setSubmitting(true);
    try {
      if (connection) {
        await updateWebTerminalConnection(connection.id, spec);
        MessagePlugin.success(t('连接已保存'));
      } else {
        await createWebTerminalConnection(spec);
        MessagePlugin.success(t('连接已添加'));
      }
      onSaved();
      onClose();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('保存失败'));
    } finally {
      setSubmitting(false);
    }
  };

  const isSsh = kind === 'ssh';
  const isLocal = kind === 'local';
  const isTelnet = kind === 'telnet';
  const savedHint = (saved: boolean) => (isEdit && saved ? t('已保存，留空则保持不变') : undefined);

  return (
    <Dialog
      header={t(isEdit ? '编辑连接' : '添加连接')}
      visible={visible}
      width={600}
      confirmBtn={{ content: t(isEdit ? '保存' : '添加'), loading: submitting }}
      cancelBtn={t('取消')}
      onConfirm={handleSubmit}
      onClose={onClose}
      onCancel={onClose}
      destroyOnClose
    >
      <div style={{ paddingRight: 8, maxHeight: '64vh', overflowY: 'auto' }}>
        <Field label={t('连接类型')}>
          <Radio.Group value={kind} onChange={(value) => changeKind(value as WebTerminalKind)}>
            <Radio.Button value='local'>{t('本机终端')}</Radio.Button>
            <Radio.Button value='ssh'>SSH</Radio.Button>
            <Radio.Button value='telnet'>Telnet</Radio.Button>
          </Radio.Group>
        </Field>
        <Field label={t('连接名称')} hint={t('可选，留空时使用主机地址或「本机终端」')}>
          <Input value={name} maxlength={NAME_MAX_LENGTH} onChange={(value) => setName(String(value))} />
        </Field>

        {!isLocal && (
          <>
            <Field label={t('主机地址')}>
              <Input value={host} placeholder='192.168.1.10' onChange={(value) => setHost(String(value))} />
            </Field>
            <Field label={t('端口')} hint={t('SSH 默认 22，Telnet 默认 23')}>
              <InputNumber
                theme='normal'
                min={PORT_MIN}
                max={PORT_MAX}
                value={port}
                onChange={(value) => setPort(typeof value === 'number' ? value : undefined)}
              />
            </Field>
          </>
        )}

        {isSsh && (
          <>
            <Field label={t('用户名')}>
              <Input value={username} onChange={(value) => setUsername(String(value))} />
            </Field>
            <Field label={t('认证方式')} hint={t('推荐使用私钥认证，避免在页面中保存密码')}>
              <Radio.Group value={authMethod} onChange={(value) => setAuthMethod(value as WebTerminalAuthMethod)}>
                <Radio value='password'>{t('密码')}</Radio>
                <Radio value='private_key'>{t('私钥')}</Radio>
              </Radio.Group>
            </Field>
            {authMethod === 'password' ? (
              <Field label={t('密码')} hint={savedHint(Boolean(connection?.hasPassword))}>
                <Input
                  type='password'
                  value={password}
                  placeholder={connection?.hasPassword ? '••••••' : ''}
                  onChange={(value) => setPassword(String(value))}
                />
              </Field>
            ) : (
              <>
                <Field
                  label={t('私钥')}
                  hint={savedHint(Boolean(connection?.hasPrivateKey)) ?? t('粘贴 PEM 或 OpenSSH 格式的私钥内容')}
                >
                  <Textarea
                    value={privateKey}
                    placeholder='-----BEGIN OPENSSH PRIVATE KEY-----'
                    autosize={{ minRows: 4, maxRows: 8 }}
                    onChange={(value) => setPrivateKey(String(value))}
                  />
                </Field>
                <Field
                  label={t('私钥口令')}
                  hint={savedHint(Boolean(connection?.hasPassphrase)) ?? t('私钥未加密时留空')}
                >
                  <Input type='password' value={passphrase} onChange={(value) => setPassphrase(String(value))} />
                </Field>
              </>
            )}
            <Field
              label={t('保活')}
              hint={t('定时发送心跳，减少闲置时被防火墙断开的情况；可设置 1 到 3600 秒，关闭后不再发送')}
            >
              <div style={{ display: 'flex', alignItems: 'center', gap: 12 }}>
                <Switch value={keepaliveOn} onChange={(value) => setKeepaliveOn(Boolean(value))} />
                {keepaliveOn && (
                  <InputNumber
                    theme='normal'
                    min={1}
                    max={KEEPALIVE_MAX}
                    suffix={t('秒')}
                    value={keepaliveSecs}
                    onChange={(value) => setKeepaliveSecs(typeof value === 'number' ? value : undefined)}
                  />
                )}
              </div>
            </Field>
          </>
        )}

        {isLocal && (
          <Field
            label={t('Shell 路径')}
            hint={t('可选。留空时使用环境变量 SHELL，再退回 /bin/sh；shell 以服务进程的用户身份运行')}
          >
            <Input value={shell} placeholder='/bin/zsh' onChange={(value) => setShell(String(value))} />
          </Field>
        )}

        {!isTelnet && (
          <Field
            label={t('测试命令')}
            hint={t('可选。检查联通性时执行一次，退出码为 0 视为通过，例如 uptime 或 echo ok')}
          >
            <Input
              value={testCommand}
              maxlength={512}
              placeholder='uptime'
              onChange={(value) => setTestCommand(String(value))}
            />
          </Field>
        )}

        <div style={{ display: 'flex', alignItems: 'center', gap: 12, marginTop: 4 }}>
          <Button variant='outline' loading={checking} onClick={handleCheck}>
            {t('检查联通性')}
          </Button>
          {isTelnet && (
            <span style={{ fontSize: 12, color: 'var(--td-text-color-secondary)' }}>
              {t('只检查端口可达，不执行测试命令')}
            </span>
          )}
        </div>
        {checkReport && (
          <div style={{ marginTop: 12 }}>
            <CheckResult report={checkReport} />
          </div>
        )}
      </div>
    </Dialog>
  );
}
