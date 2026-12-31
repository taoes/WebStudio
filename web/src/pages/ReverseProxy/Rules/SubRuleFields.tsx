import React from 'react';
import { Button, Input, Radio, Select, Switch, Textarea } from 'tdesign-react';
import { useI18n } from 'i18n';
import type { SubDraft } from './draft';
import { Field } from './shared';
import Style from './rules.module.less';
import { FolderIcon } from 'tdesign-icons-react';

interface ISubRuleFieldsProps {
  /** 子规则草稿（含默认规则）。 */
  sub: SubDraft;
  /** 是否为默认规则：默认规则没有名称与前端地址。 */
  isDefault?: boolean;
  /** 已有的分组名，用于分组下拉选择。 */
  groups: string[];
  /** 修改字段。 */
  onChange: (changes: Partial<SubDraft>) => void;
  /** 打开分组管理弹窗。 */
  onManageGroups: () => void;
}

/**
 * 子规则（与默认规则）的编辑字段，两者共用同一套表单。
 * 字段与顺序参照截图：名称、开关、分组、服务类型、前端/后端地址、CorazaWAF、各转发开关与安全设置。
 */
export default function SubRuleFields({ sub, isDefault = false, groups, onChange, onManageGroups }: ISubRuleFieldsProps) {
  const { t } = useI18n();

  return (
    <>
      {!isDefault && (
        <Field label={t('子规则名称')}>
          <Input value={sub.name} placeholder={t('可留空')} onChange={(value) => onChange({ name: value })} />
        </Field>
      )}

      {!isDefault && (
        <Field label={t('子规则开关')}>
          <Switch value={sub.enabled} onChange={(value) => onChange({ enabled: value })} />
        </Field>
      )}

      <Field label={t('分组')}>
        <div className={Style.inlineRow}>
          {/* 只能从分组列表中选择，新分组需先在“分组管理”中添加。 */}
          <Select
            value={sub.group || undefined}
            placeholder={t('未分组')}
            filterable
            clearable
            options={groups.map((group) => ({ label: group, value: group }))}
            onChange={(value) => onChange({ group: typeof value === 'string' ? value : '' })}
          />
          <Button icon={<FolderIcon />} variant='text' theme='primary' onClick={onManageGroups}>
            {t('分组管理')}
          </Button>
        </div>
      </Field>

      <Field label={t('服务类型')}>
        <Radio.Group value={sub.service_type} onChange={() => onChange({ service_type: 'reverse_proxy' })}>
          <Radio value='reverse_proxy'>{t('反向代理')}</Radio>
        </Radio.Group>
      </Field>

      {!isDefault && (
        <Field label={t('前端地址')} hint={t('每行一个域名，支持 *.example.com 通配')}>
          <Textarea
            value={sub.frontend_text}
            autosize={{ minRows: 2, maxRows: 5 }}
            onChange={(value) => onChange({ frontend_text: value })}
          />
        </Field>
      )}

      <Field
        label={t('后端地址')}
        hint={isDefault ? t('未设置时，未匹配的域名将返回 404') : t('每行一个 http(s)://地址，多个时轮询')}
      >
        <Textarea
          value={sub.backend_text}
          placeholder='http://192.168.1.10:8080'
          autosize={{ minRows: 2, maxRows: 5 }}
          onChange={(value) => onChange({ backend_text: value })}
        />
      </Field>

      <Field label={t('CorazaWAF')} pending>
        <Select
          value={sub.corazawaf}
          options={[{ label: t('无'), value: 'none' }]}
          onChange={(value) => onChange({ corazawaf: String(value) })}
        />
      </Field>

      <Field label={t('万事大吉')} pending pendingText={t('含义待确认')}>
        <Switch value={sub.all_good} onChange={(value) => onChange({ all_good: value })} />
      </Field>

      <Field label={t('忽略后端TLS证书验证')} hint={t('后端为 https 且使用自签证书时开启')}>
        <Switch
          value={sub.ignore_backend_tls_verify}
          onChange={(value) => onChange({ ignore_backend_tls_verify: value })}
        />
      </Field>

      <Field label={t('使用目标地址Host请求头')} hint={t('开启后 Host 请求头为后端地址，关闭则保留访问时的域名')}>
        <Switch value={sub.use_target_host} onChange={(value) => onChange({ use_target_host: value })} />
      </Field>

      <Field label={t('自动反代重定向')} hint={t('把后端返回的重定向地址改写为前端域名')}>
        <Switch value={sub.auto_redirect} onChange={(value) => onChange({ auto_redirect: value })} />
      </Field>

      <Field label={t('记录访问日志')}>
        <Switch value={sub.access_log} onChange={(value) => onChange({ access_log: value })} />
      </Field>

      <div className={Style.securityBox}>
        <div className={Style.securityTitle}>{t('安全设置')}</div>
        <Field label={t('基本认证')} hint={t('凭证来自规则的「规则全局认证设置」')}>
          <Switch value={sub.basic_auth} onChange={(value) => onChange({ basic_auth: value })} />
        </Field>
        <Field label={t('网页认证')} pending>
          <Switch value={sub.web_auth} onChange={(value) => onChange({ web_auth: value })} />
        </Field>
      </div>
    </>
  );
}
