import { useState } from 'react';
import { Button, Drawer, Input, InputNumber, MessagePlugin, Radio, Space, Textarea } from 'tdesign-react';
import { defaultRecord, DomainSpec, RecordSpec, RecordType } from 'services/ddns';
import { useI18n } from 'i18n';
import Field from '../Field';

interface IRecordFormProps {
  /** 是否显示弹窗。 */
  visible: boolean;
  /** 编辑的记录；为 undefined 时表示新增。 */
  record?: RecordSpec;
  /** 关闭弹窗（取消或确认后调用）。 */
  onClose: () => void;
  /** 确认后回调，把修改后的记录交给任务表单。 */
  onConfirm: (record: RecordSpec) => void;
}

/** 可插入记录内容的模板变量。 */
const CONTENT_VARS = [
  { label: '{ipv4Addr}', value: '{ipv4Addr}' },
  { label: '{ipv6Addr}', value: '{ipv6Addr}' },
];

/**
 * 解析记录的编辑弹窗。一条记录可包含多个域名（每行一个），共享同一类型、内容与 TTL。
 * 每个域名的同步开关在任务详情的域名列表中单独控制，这里只编辑域名文本：
 * 保存时沿用已有域名的开关状态，新增的域名默认开启。
 */
export default function RecordForm({ visible, record, onClose, onConfirm }: IRecordFormProps) {
  const { t } = useI18n();
  // 每次打开弹窗时由父组件通过 key 重新挂载，因此初始化只在组件创建时执行一次。
  const [spec, setSpec] = useState<RecordSpec>(() => ({ ...defaultRecord, ...record }));
  // 域名以文本形式编辑，每行一个；与 spec.domains 的转换集中在下方的两个函数中。
  const [names, setNames] = useState<string>(() => (record?.domains ?? []).map((domain) => domain.name).join('\n'));
  const patch = (changes: Partial<RecordSpec>) => setSpec((prev) => ({ ...prev, ...changes }));

  /** 校验并确认。 */
  const handleConfirm = () => {
    const domains = toDomains(names, record?.domains ?? []);
    if (domains.length === 0) {
      MessagePlugin.error(t('请填写记录名，每行一个域名'));
      return;
    }
    if (!spec.content.trim()) {
      MessagePlugin.error(t('请填写记录内容'));
      return;
    }
    onConfirm({ ...spec, domains, content: spec.content.trim() });
  };

  return (
    <Drawer
      header={record ? t('编辑解析记录') : t('添加解析记录')}
      visible={visible}
      size='33%'
      closeOnOverlayClick={false}
      onClose={onClose}
      onCancel={onClose}
      confirmBtn={{ content: t('确定'), theme: 'primary' }}
      onConfirm={handleConfirm}
      cancelBtn={t('取消')}
      destroyOnClose
    >
      <div>
        <Field label={t('备注')} hint={t('仅用于展示，可留空')}>
          <Input
            value={spec.remark}
            onChange={(value) => patch({ remark: String(value) })}
            placeholder={t('例如 家庭宽带')}
          />
        </Field>
        <Field label={t('记录名')} hint={t('每行一个，支持 web、@ 或完整域名，如 web.example.com')}>
          <Textarea
            value={names}
            onChange={(value) => setNames(String(value))}
            autosize={{ minRows: 3, maxRows: 6 }}
            placeholder={'web\napi\n@'}
          />
        </Field>
        <Field label={t('记录类型')}>
          <Radio.Group value={spec.record_type} onChange={(value) => patch({ record_type: value as RecordType })}>
            <Radio.Button value='AAAA'>AAAA（IPv6）</Radio.Button>
            <Radio.Button value='A'>A（IPv4）</Radio.Button>
          </Radio.Group>
        </Field>
        <Field label={t('记录内容')} hint={t('可使用 {ipv4Addr}、{ipv6Addr} 等变量，也可以直接写固定地址')}>
          <Space direction='vertical' size={8} style={{ width: '100%' }}>
            <Input value={spec.content} onChange={(value) => patch({ content: String(value) })} />
            <Space size={8}>
              {CONTENT_VARS.map((item) => (
                <Button key={item.value} size='small' variant='outline' onClick={() => patch({ content: item.value })}>
                  {t('替换为')} {item.label}
                </Button>
              ))}
            </Space>
          </Space>
        </Field>
        <Field label={t('TTL（秒）')} hint={t('0 表示使用服务商默认值')}>
          <InputNumber
            value={spec.ttl}
            min={0}
            max={86400}
            theme='normal'
            onChange={(value) => patch({ ttl: Number(value) || 0 })}
          />
        </Field>
        <Field label={t('线路')} hint={t('留空表示默认线路，Cloudflare 不支持线路')}>
          <Input value={spec.line} onChange={(value) => patch({ line: String(value) })} placeholder={t('默认线路')} />
        </Field>
      </div>
    </Drawer>
  );
}

/**
 * 把文本框中的域名转换为域名列表：去掉空行与首尾空白，按出现顺序去重。
 * 已存在的域名沿用原来的同步开关，新增的域名默认开启。
 */
function toDomains(text: string, existing: DomainSpec[]): DomainSpec[] {
  const seen = new Set<string>();
  const domains: DomainSpec[] = [];
  text.split('\n').forEach((line) => {
    const name = line.trim();
    if (!name || seen.has(name)) {
      return;
    }
    seen.add(name);
    const known = existing.find((domain) => domain.name === name);
    domains.push({ name, sync_enabled: known ? known.sync_enabled : true });
  });
  return domains;
}
