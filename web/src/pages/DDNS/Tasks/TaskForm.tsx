import { useEffect, useState, type ReactNode } from 'react';
import {
  Button,
  Drawer,
  Input,
  InputNumber,
  MessagePlugin,
  Popconfirm,
  Radio,
  Select,
  Space,
  Switch,
  Table,
  Tag,
  Textarea,
} from 'tdesign-react';
import {
  ApiNetwork,
  createTask,
  defaultTaskSpec,
  getSettings,
  IpMode,
  listNicNames,
  IpSetting,
  ProviderKind,
  RecordSpec,
  TaskMode,
  TaskSpec,
  TaskView,
  listNicAddresses,
  testIp,
  updateTask,
  WebhookSetting,
} from 'services/ddns';
import { useI18n } from 'i18n';
import Field from '../Field';
import Style from '../ddns.module.less';
import { referencesVar } from '../format';
import { WEBHOOK_PRESETS } from '../presets';
import RecordForm from './RecordForm';

interface ITaskFormProps {
  /** 是否显示弹窗。 */
  visible: boolean;
  /** 编辑的任务；为 undefined 时表示新增。 */
  task?: TaskView;
  /** 关闭弹窗。 */
  onClose: () => void;
  /** 保存成功后回调，父组件据此刷新列表。 */
  onSaved: () => void;
}

/** 从任务视图中去掉 id、运行状态等字段，得到可编辑的配置。 */
function toSpec(task?: TaskView): TaskSpec {
  if (!task) {
    return JSON.parse(JSON.stringify(defaultTaskSpec)) as TaskSpec;
  }
  const { id: _id, running: _running, status: _status, ...spec } = task;
  return JSON.parse(JSON.stringify(spec)) as TaskSpec;
}

/** 记录列表中的一行，附带数组下标便于编辑与删除。 */
interface IRecordRow extends RecordSpec {
  /** 表格行 key，等于记录在列表中的下标。 */
  key: number;
}

/**
 * 新增 / 编辑动态域名任务的弹窗。
 * 简易模式只展示常用项；定制模式额外展示 DNS 接口的网络类型与代理、IP 选择规则与查询接口等高级设置。
 * 是否展示 IPv4 / IPv6 设置取决于模板是否引用了对应变量，与服务端的自动启用规则一致。
 */
export default function TaskForm({ visible, task, onClose, onSaved }: ITaskFormProps) {
  const { t } = useI18n();
  const isEdit = Boolean(task);
  // 每次打开弹窗时由父组件通过 key 重新挂载，因此初始化只在组件创建时执行一次。
  const [spec, setSpec] = useState<TaskSpec>(() => toSpec(task));
  const [submitting, setSubmitting] = useState(false);
  const [editingRecord, setEditingRecord] = useState<{ index?: number } | null>(null);
  const [globalWebhook, setGlobalWebhook] = useState<boolean | null>(null);
  const [testing, setTesting] = useState<'ipv4' | 'ipv6' | null>(null);
  const custom = spec.mode === 'custom';

  // 读取全局 Webhook 开关，仅用于在任务表单里给出提示。
  useEffect(() => {
    getSettings()
      .then((settings) => setGlobalWebhook(settings.webhook_enabled))
      .catch(() => setGlobalWebhook(null));
  }, []);

  /** 局部更新任务配置。 */
  const patch = (changes: Partial<TaskSpec>) => setSpec((prev) => ({ ...prev, ...changes }));
  /** 局部更新某个协议族的 IP 设置。 */
  const patchIp = (key: 'ipv4' | 'ipv6', changes: Partial<IpSetting>) =>
    setSpec((prev) => ({ ...prev, [key]: { ...prev[key], ...changes } }));
  /** 局部更新 Webhook 设置。 */
  const patchWebhook = (changes: Partial<WebhookSetting>) =>
    setSpec((prev) => ({ ...prev, webhook: { ...prev.webhook, ...changes } }));

  // 模板引用的变量决定需要获取哪个协议族的 IP。
  const texts = [
    ...spec.records.map((record) => record.content),
    spec.webhook.url,
    spec.webhook.headers,
    spec.webhook.body,
  ];
  const needV4 = texts.some((text) => referencesVar(text, 'ipv4Addr'));
  const needV6 = texts.some((text) => referencesVar(text, 'ipv6Addr'));

  /** 保存记录列表中的一条：下标为空时新增，否则替换。 */
  const saveRecord = (index: number | undefined, record: RecordSpec) => {
    setSpec((prev) => {
      const records = [...prev.records];
      if (index === undefined) {
        records.push(record);
      } else {
        records[index] = record;
      }
      return { ...prev, records };
    });
    setEditingRecord(null);
  };

  /** 删除一条记录。 */
  const removeRecord = (index: number) => {
    setSpec((prev) => ({ ...prev, records: prev.records.filter((_, i) => i !== index) }));
  };

  /** 测试 IP 获取：按当前设置探测一次，结果用消息提示。 */
  const handleTestIp = async (ipv6: boolean) => {
    const key = ipv6 ? 'ipv6' : 'ipv4';
    setTesting(key);
    try {
      const ip = await testIp(ipv6, spec[key]);
      MessagePlugin.success(t('探测成功：{ip}', { ip }));
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('探测失败'));
    } finally {
      setTesting(null);
    }
  };

  /** 应用 Webhook 预设：填充方法、请求头、请求体与成功检测设置，接口地址保留由用户填写。 */
  const applyPreset = (label: string) => {
    const preset = WEBHOOK_PRESETS.find((item) => item.label === label);
    if (preset) {
      patchWebhook(preset.values);
    }
  };

  /** 提交：新增或修改，成功后关闭弹窗。 */
  const handleSubmit = async () => {
    if (spec.records.length === 0) {
      MessagePlugin.error(t('请至少添加一条解析记录'));
      return;
    }
    setSubmitting(true);
    try {
      if (task) {
        await updateTask(task.id, spec);
        MessagePlugin.success(t('任务已保存'));
      } else {
        await createTask(spec);
        MessagePlugin.success(t('任务已添加'));
      }
      onSaved();
      onClose();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('保存失败'));
    } finally {
      setSubmitting(false);
    }
  };

  const rows: IRecordRow[] = spec.records.map((record, index) => ({ ...record, key: index }));

  return (
    <Drawer
      header={isEdit ? t('修改 DDNS 任务') : t('DDNS 任务添加')}
      visible={visible}
      size='33%'
      onClose={onClose}
      onCancel={onClose}
      confirmBtn={{ content: isEdit ? t('修改任务') : t('添加任务'), theme: 'primary', loading: submitting }}
      onConfirm={handleSubmit}
      cancelBtn={t('取消')}
      closeOnOverlayClick={false}
      destroyOnClose
      className={Style.drawer}
    >
      <div className={Style.body}>
        <Section title={t('任务配置')}>
          <Field label={t('任务名称')}>
            <Input value={spec.name} onChange={(value) => patch({ name: String(value) })} placeholder={t('可以留空')} />
          </Field>
          <Space>
            <Field label={t('任务开关')}>
              <Switch value={spec.enabled} onChange={(value) => patch({ enabled: Boolean(value) })} />
            </Field>
            <Field label={t('调试模式')}>
              <Switch value={spec.debug} onChange={(value) => patch({ debug: Boolean(value) })} />
            </Field>
          </Space>
          <Field label={t('操作模式')}>
            <Radio.Group value={spec.mode} onChange={(value) => patch({ mode: value as TaskMode })}>
              <Radio value='simple'>{t('简易模式')}</Radio>
              <Radio value='custom'>{t('定制模式')}</Radio>
            </Radio.Group>
          </Field>
        </Section>

        <Section title={t('DNS 服务商设置')}>
          <Field label={t('托管服务商')}>
            <Select
              value={spec.provider}
              options={[
                { label: t('阿里云'), value: 'aliyun' },
                { label: 'Cloudflare', value: 'cloudflare' },
              ]}
              onChange={(value) => patch({ provider: value as ProviderKind })}
            />
          </Field>
          <Field label={t('主域名')} hint={t('例如 example.com，记录名将以它为后缀')}>
            <Input value={spec.zone} onChange={(value) => patch({ zone: String(value) })} placeholder='example.com' />
          </Field>
          {spec.provider === 'aliyun' && (
            <Field label='AccessKey ID'>
              <Input value={spec.access_key_id} onChange={(value) => patch({ access_key_id: String(value) })} />
            </Field>
          )}
          <Field
            label={spec.provider === 'cloudflare' ? t('API 令牌') : 'AccessKey Secret'}
            hint={spec.provider === 'cloudflare' ? t('需要有该区域的 DNS 编辑权限') : undefined}
          >
            <Input
              type='password'
              value={spec.access_key_secret}
              onChange={(value) => patch({ access_key_secret: String(value) })}
            />
          </Field>
          <Field label={t('强制同步（秒）')} hint={t('即使 IP 未变化，超过该时间也会重新同步一次，范围 60~86400')}>
            <InputNumber
              value={spec.force_sync_secs}
              min={60}
              max={86400}
              theme='normal'
              onChange={(value) => patch({ force_sync_secs: Number(value) })}
            />
          </Field>
          <Field label={t('首次执行延迟（秒）')} hint={t('启动后等待多久再第一次执行，用于等待网络就绪')}>
            <InputNumber
              value={spec.first_delay_secs}
              min={0}
              max={3600}
              theme='normal'
              onChange={(value) => patch({ first_delay_secs: Number(value) })}
            />
          </Field>
          <Field label={t('检测周期（秒）')} hint={t('两次检测之间的间隔，范围 30~3600')}>
            <InputNumber
              value={spec.check_interval_secs}
              min={30}
              max={3600}
              theme='normal'
              onChange={(value) => patch({ check_interval_secs: Number(value) })}
            />
          </Field>
          {custom && (
            <>
              <Field label={t('DNS 接口网络类型')} hint={t('服务商接口调用走 IPv4 还是 IPv6')}>
                <Select
                  value={spec.api_network}
                  options={[
                    { label: t('tcp（系统选择）'), value: 'tcp' },
                    { label: 'tcp4', value: 'tcp4' },
                    { label: 'tcp6', value: 'tcp6' },
                  ]}
                  onChange={(value) => patch({ api_network: value as ApiNetwork })}
                />
              </Field>
              <Field label={t('DNS 接口代理')} hint={t('留空表示不使用代理，支持 http://、https://、socks5://')}>
                <Input
                  value={spec.api_proxy}
                  onChange={(value) => patch({ api_proxy: String(value) })}
                  placeholder={t('不使用代理')}
                />
              </Field>
            </>
          )}
        </Section>

        {needV4 ? (
          <IpSection
            title={t('IPv4 设置（{ipv4Addr} 已被引用，自动启用）')}
            ipv6={false}
            setting={spec.ipv4}
            testing={testing === 'ipv4'}
            onChange={(changes) => patchIp('ipv4', changes)}
            onTest={() => handleTestIp(false)}
          />
        ) : (
          <Hint text={t('模板中没有使用 {ipv4Addr}，无需配置 IPv4 获取方式。')} />
        )}
        {needV6 ? (
          <IpSection
            title={t('IPv6 设置（{ipv6Addr} 已被引用，自动启用）')}
            ipv6
            setting={spec.ipv6}
            testing={testing === 'ipv6'}
            onChange={(changes) => patchIp('ipv6', changes)}
            onTest={() => handleTestIp(true)}
          />
        ) : (
          <Hint text={t('模板中没有使用 {ipv6Addr}，无需配置 IPv6 获取方式。')} />
        )}

        <Section
          title={t('解析记录')}
          action={
            <Button size='small' theme='primary' variant='outline' onClick={() => setEditingRecord({})}>
              {t('添加记录')}
            </Button>
          }
        >
          {rows.length === 0 ? (
            <Hint text={t('还没有解析记录，点击“添加记录”开始配置。')} />
          ) : (
            <Table
              rowKey='key'
              size='small'
              data={rows}
              columns={[
                { colKey: 'remark', title: t('备注'), width: 110, cell: ({ row }) => row.remark || '—' },
                {
                  colKey: 'domains',
                  title: t('记录名'),
                  cell: ({ row }) => row.domains.map((domain) => domain.name).join('、') || '—',
                },
                {
                  colKey: 'record_type',
                  title: t('类型'),
                  width: 80,
                  cell: ({ row }) => <Tag variant='light'>{row.record_type}</Tag>,
                },
                { colKey: 'content', title: t('内容'), cell: ({ row }) => <code>{row.content}</code> },
                {
                  colKey: 'op',
                  title: t('操作'),
                  width: 130,
                  cell: ({ row }) => (
                    <Space size={4}>
                      <Button
                        size='small'
                        variant='text'
                        theme='primary'
                        onClick={() => setEditingRecord({ index: row.key })}
                      >
                        {t('编辑')}
                      </Button>
                      <Popconfirm content={t('确认删除这条记录？')} onConfirm={() => removeRecord(row.key)}>
                        <Button size='small' variant='text' theme='danger'>
                          {t('删除')}
                        </Button>
                      </Popconfirm>
                    </Space>
                  ),
                },
              ]}
            />
          )}
        </Section>

        <Section title='Webhook'>
          {globalWebhook === false && (
            <Hint text={t('全局 Webhook 当前未开启，即使这里启用也不会发送。可在「动态域名设置」中开启。')} />
          )}
          <Field label={t('启用 Webhook')}>
            <Switch value={spec.webhook.enabled} onChange={(value) => patchWebhook({ enabled: Boolean(value) })} />
          </Field>
          {spec.webhook.enabled && (
            <>
              <Field
                label={t('变量缺失时跳过')}
                hint={t('开启后，模板引用的变量（如 IP 获取失败）缺失时不发送，避免把未替换的占位符发出去')}
              >
                <Switch
                  value={spec.webhook.ignore_missing_var}
                  onChange={(value) => patchWebhook({ ignore_missing_var: Boolean(value) })}
                />
              </Field>
              <Field label={t('常见服务商')} hint={t('选择后填充请求方法、请求头与请求体，接口地址仍需自行填写')}>
                <Select
                  placeholder={t('选择预设（可选）')}
                  clearable
                  options={WEBHOOK_PRESETS.map((item) => ({ label: t(item.label), value: item.label }))}
                  onChange={(value) => applyPreset(String(value ?? ''))}
                />
              </Field>
              <Field label={t('接口地址')} hint={t('可以使用 {ipv4Addr}、{ipv6Addr}、{domains}、{time} 等变量')}>
                <Input
                  value={spec.webhook.url}
                  onChange={(value) => patchWebhook({ url: String(value) })}
                  placeholder='https://'
                />
              </Field>
              <Field label={t('请求方法')}>
                <Select
                  value={spec.webhook.method}
                  options={['POST', 'GET', 'PUT', 'PATCH', 'DELETE'].map((item) => ({ label: item, value: item }))}
                  onChange={(value) => patchWebhook({ method: String(value) })}
                />
              </Field>
              <Field label={t('请求头')} hint={t('每行一个，格式为 名称: 值')}>
                <Textarea
                  value={spec.webhook.headers}
                  onChange={(value) => patchWebhook({ headers: String(value) })}
                  autosize={{ minRows: 2, maxRows: 4 }}
                />
              </Field>
              <Field label={t('请求体')}>
                <Textarea
                  value={spec.webhook.body}
                  onChange={(value) => patchWebhook({ body: String(value) })}
                  autosize={{ minRows: 4, maxRows: 10 }}
                />
              </Field>
              <Field label={t('重试次数')} hint={t('失败后额外重试的次数，范围 0~10')}>
                <InputNumber
                  value={spec.webhook.retries}
                  min={0}
                  max={10}
                  theme='normal'
                  onChange={(value) => patchWebhook({ retries: Number(value) })}
                />
              </Field>
              <Field label={t('跳过返回内容检测')} hint={t('关闭后，返回内容必须包含下方的成功标识文本才算成功')}>
                <Switch
                  value={spec.webhook.skip_success_check}
                  onChange={(value) => patchWebhook({ skip_success_check: Boolean(value) })}
                />
              </Field>
              {!spec.webhook.skip_success_check && (
                <Field label={t('成功标识')}>
                  <Input
                    value={spec.webhook.success_keyword}
                    onChange={(value) => patchWebhook({ success_keyword: String(value) })}
                  />
                </Field>
              )}
            </>
          )}
        </Section>
      </div>

      {editingRecord && (
        <RecordForm
          key={editingRecord.index ?? 'new'}
          visible
          record={editingRecord.index === undefined ? undefined : spec.records[editingRecord.index]}
          onClose={() => setEditingRecord(null)}
          onConfirm={(record) => saveRecord(editingRecord.index, record)}
        />
      )}
    </Drawer>
  );
}

/** 表单中的一个分组，带标题与可选的右侧操作。标题由调用方翻译后传入。 */
function Section({ title, action, children }: { title: string; action?: ReactNode; children: ReactNode }) {
  return (
    <div className={Style.section}>
      <div className={Style.sectionHeader}>
        <div className={Style.sectionTitle}>{title}</div>
        {action}
      </div>
      {children}
    </div>
  );
}

/** 灰色提示行。文字由调用方翻译后传入。 */
function Hint({ text }: { text: string }) {
  return <div className={Style.hintBlock}>{text}</div>;
}

/**
 * “默认”选项的占位值。下拉框的选项值不能是空字符串（空串在组件里可能被当作未选中），
 * 所以用它代表存储中的空规则，保存时再换回空串。
 */
const AUTO_VALUE = 'auto';

interface IIpSectionProps {
  /** 分组标题。 */
  title: string;
  /** 是否为 IPv6；决定向服务端请求哪个协议族的网卡地址。 */
  ipv6: boolean;
  /** 当前协议族的 IP 设置。 */
  setting: IpSetting;
  /** 是否正在探测。 */
  testing: boolean;
  /** 修改设置。 */
  onChange: (changes: Partial<IpSetting>) => void;
  /** 触发探测。 */
  onTest: () => void;
}

/** 判断选择规则是否为纯序号（旧配置中的数字写法）。 */
const isOrdinal = (rule: string): boolean => /^\d+$/.test(rule);

/**
 * IPv4 / IPv6 的获取设置分组。
 *
 * 选择规则只在“通过网卡获取”时生效，因此只在该模式下展示，简单模式与定制模式都显示，
 * 否则用户无法在界面上看到或修改规则。规则用下拉框选择：选项来自网卡上的真实可用地址
 * 与按网段前缀生成的正则，用户无需手动输入序号或正则。
 */
function IpSection({ title, ipv6, setting, testing, onChange, onTest }: IIpSectionProps) {
  const { t } = useI18n();
  const nicMode = setting.mode === 'nic';
  const nic = setting.nic.trim();
  const showSelector = nicMode;
  const [addresses, setAddresses] = useState<string[]>([]);
  const [prefixes, setPrefixes] = useState<string[]>([]);
  const [loadingAddresses, setLoadingAddresses] = useState(false);
  const [nicNames, setNicNames] = useState<string[]>([]);
  const [loadingNics, setLoadingNics] = useState(false);

  // 只在网卡模式下读取本机网卡名作为下拉选项；cancelled 防止卸载后的回写。
  useEffect(() => {
    if (!nicMode) {
      return;
    }
    let cancelled = false;
    setLoadingNics(true);
    listNicNames()
      .then((list) => {
        if (!cancelled) {
          setNicNames(list);
        }
      })
      .catch((err: Error) => {
        if (!cancelled) {
          setNicNames([]);
          MessagePlugin.error(err.message);
        }
      })
      .finally(() => {
        if (!cancelled) {
          setLoadingNics(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [nicMode]);

  // 网卡名或模式变化时重新读取可选项；cancelled 防止旧请求的结果覆盖新请求。
  useEffect(() => {
    if (!showSelector) {
      return;
    }
    let cancelled = false;
    setLoadingAddresses(true);
    listNicAddresses(ipv6, nic)
      .then((options) => {
        if (!cancelled) {
          setAddresses(options.addresses);
          setPrefixes(options.prefixes);
        }
      })
      .catch((err: Error) => {
        if (!cancelled) {
          setAddresses([]);
          setPrefixes([]);
          MessagePlugin.error(err.message);
        }
      })
      .finally(() => {
        if (!cancelled) {
          setLoadingAddresses(false);
        }
      });
    return () => {
      cancelled = true;
    };
  }, [showSelector, ipv6, nic]);

  // 下拉选项：默认项 + 按序号选择（从 1 开始，与后端 pick_candidate 一致）+ 按网段前缀的正则。
  // 序号选项的值是纯数字，正则选项的值以 ^ 开头，两者不会冲突。
  const selected = setting.selector.trim();
  const options: { label: string; value: string }[] = [
    { label: t('第一个可用地址（默认）'), value: AUTO_VALUE },
    ...addresses.map((address, index) => ({
      label: t('第 {n} 个：{ip}', { n: index + 1, ip: address }),
      value: String(index + 1),
    })),
    ...prefixes.map((pattern) => ({
      label: t('按网段前缀匹配（正则）：{rule}', { rule: pattern }),
      value: pattern,
    })),
  ];
  // 旧配置兼容：已保存的序号若超出当前网卡地址数，或保存的是正则，仍保留为一个选项，
  // 避免打开表单时被静默改成默认值。读取中不补选项，防止闪现误导文案。
  if (!loadingAddresses && selected !== '' && !options.some((option) => option.value === selected)) {
    options.push(
      isOrdinal(selected)
        ? { label: t('第 {n} 个（当前网卡上没有该地址）', { n: selected }), value: selected }
        : { label: t('正则（旧配置）：{rule}', { rule: selected }), value: selected },
    );
  }

  // 网卡下拉选项：本机网卡名；已保存的网卡名若本机没有，仍保留为一个选项，避免打开表单时被清空。
  const nicOptions: { label: string; value: string }[] = nicNames.map((name) => ({ label: name, value: name }));
  if (nic !== '' && !loadingNics && !nicNames.includes(nic)) {
    nicOptions.push({ label: t('{nic}（本机未找到）', { nic }), value: nic });
  }

  return (
    <Section title={title}>
      <Field label={t('获取公网 IP 方式')}>
        <Radio.Group value={setting.mode} onChange={(value) => onChange({ mode: value as IpMode })}>
          <Radio value='url'>{t('通过接口获取')}</Radio>
          <Radio value='nic'>{t('通过网卡获取')}</Radio>
        </Radio.Group>
      </Field>
      {setting.mode === 'nic' ? (
        <Field label={t('网卡名称')} hint={t('从本机网卡中选择，可输入关键字筛选')}>
          <Select
            value={nic}
            options={nicOptions}
            filterable
            loading={loadingNics}
            placeholder={t('请选择网卡')}
            onChange={(value) => onChange({ nic: String(value) })}
          />
        </Field>
      ) : (
        <Field label={t('查询接口')} hint={t('每行一个，按顺序尝试；留空使用内置接口')}>
          <Textarea
            value={setting.urls.join('\n')}
            onChange={(value) =>
              onChange({
                urls: String(value)
                  .split('\n')
                  .map((line) => line.trim())
                  .filter(Boolean),
              })
            }
            autosize={{ minRows: 2, maxRows: 4 }}
            placeholder='https://6.ipw.cn'
          />
        </Field>
      )}
      {showSelector && (
        <Field
          label={t('IP 选择匹配规则')}
          hint={
            loadingAddresses
              ? t('正在读取网卡地址…')
              : addresses.length === 0
                ? t('未找到该网卡的可用地址，请检查网卡名称')
                : t('序号只计可用地址（已排除回环、链路本地、唯一本地地址）')
          }
        >
          <Select
            value={selected === '' ? AUTO_VALUE : selected}
            options={options}
            loading={loadingAddresses}
            onChange={(value) => onChange({ selector: value === AUTO_VALUE ? '' : String(value) })}
          />
        </Field>
      )}
      <Field label={t('探测')}>
        <Button size='small' theme='primary' variant='outline' loading={testing} onClick={onTest}>
          {t('IP 选择匹配测试')}
        </Button>
      </Field>
    </Section>
  );
}
