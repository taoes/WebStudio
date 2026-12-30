import React, { useState } from 'react';
import { Checkbox, Drawer, Input, InputNumber, MessagePlugin, Radio, Switch, Textarea } from 'tdesign-react';
import {
  createRule,
  defaultRuleSpec,
  IpFilterMode,
  Network,
  RuleMode,
  RuleSpec,
  RuleView,
  updateRule,
} from 'services/portforward';
import { useI18n } from 'i18n';
import { NETWORK_OPTIONS } from '../format';
import Space from 'tdesign-react/es/space/Space';

interface IRuleFormProps {
  /** 是否显示弹窗。 */
  visible: boolean;
  /** 编辑的规则；为 undefined 时表示新增。 */
  rule?: RuleView;
  /** 关闭弹窗（取消或保存成功后调用）。 */
  onClose: () => void;
  /** 保存成功后回调，父组件据此刷新列表。 */
  onSaved: () => void;
}

/** 把编辑的规则转换为表单初始状态；新增时使用默认值。 */
function toSpec(rule?: RuleView): RuleSpec {
  if (!rule) {
    return { ...defaultRuleSpec };
  }
  // 去掉运行状态与统计字段，只保留可编辑内容
  const {
    id: _id,
    status: _status,
    error: _error,
    listeners: _listeners,
    upload_bytes: _up,
    download_bytes: _down,
    tcp_connections: _tcp,
    udp_sessions: _udp,
    ...spec
  } = rule;
  return spec;
}

/**
 * 新增 / 编辑转发规则的弹窗。
 * 简易模式只展示名称、转发类型、端口与目标；定制模式展开监听地址、IP 过滤、连接数、限速等高级选项。
 * 字段校验交给服务端完成，错误信息直接展示，避免前后端规则不一致。
 */
export default function RuleForm({ visible, rule, onClose, onSaved }: IRuleFormProps) {
  const { t } = useI18n();
  const isEdit = Boolean(rule);
  // 每次打开弹窗时由父组件通过 key 重新挂载，因此初始化只在组件创建时执行一次。
  const [spec, setSpec] = useState<RuleSpec>(() => toSpec(rule));
  const [submitting, setSubmitting] = useState(false);
  const custom = spec.mode === 'custom';

  /** 局部更新表单字段。 */
  const patch = (changes: Partial<RuleSpec>) => setSpec((prev) => ({ ...prev, ...changes }));

  /** 全选 / 全不选转发类型。 */
  const allNetworks = NETWORK_OPTIONS.map((item) => item.value);
  const selectedCount = spec.networks.length;
  const allChecked = selectedCount === allNetworks.length;
  const toggleAll = (checked: boolean) => patch({ networks: checked ? [...allNetworks] : [] });

  /** 提交：新增或修改，成功后关闭弹窗。 */
  const handleSubmit = async () => {
    if (spec.networks.length === 0) {
      MessagePlugin.error(t('请至少选择一种转发类型'));
      return;
    }
    if (!spec.listen_ports.trim() || !spec.target_host.trim() || !spec.target_port.trim()) {
      MessagePlugin.error(t('请填写监听端口、目标地址与目标端口'));
      return;
    }
    setSubmitting(true);
    try {
      const payload: RuleSpec = {
        ...spec,
        name: spec.name.trim(),
        listen_ports: spec.listen_ports.trim(),
        target_host: spec.target_host.trim(),
        target_port: spec.target_port.trim(),
      };
      if (rule) {
        await updateRule(rule.id, payload);
      } else {
        await createRule(payload);
      }
      MessagePlugin.success(t(isEdit ? '规则已保存' : '规则已添加'));
      onSaved();
      onClose();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('保存规则失败'));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Drawer
      header={t(isEdit ? '编辑转发规则' : '添加转发规则')}
      visible={visible}
      size='33%'
      confirmBtn={{ content: t(isEdit ? '保存' : '添加'), loading: submitting }}
      cancelBtn={t('取消')}
      onConfirm={handleSubmit}
      onClose={onClose}
      closeOnOverlayClick={false}
      destroyOnClose
    >
      <div style={{ paddingRight: 8 }}>
        <Field label={t('规则名称')}>
          <Input value={spec.name} placeholder={t('可留空')} onChange={(value) => patch({ name: value })} />
        </Field>

        <Field label={t('操作模式')}>
          <Radio.Group value={spec.mode} onChange={(value) => patch({ mode: value as RuleMode })}>
            <Radio value='simple'>{t('简易模式')}</Radio>
            <Radio value='custom'>{t('定制模式')}</Radio>
          </Radio.Group>
        </Field>

        <Field label={t('转发类型')}>
          <Space>
          <Checkbox
            checked={allChecked}
            indeterminate={selectedCount > 0 && !allChecked}
            onChange={(checked) => toggleAll(checked)}
          >
            {t('全选')}
          </Checkbox>
          <Checkbox.Group
            value={spec.networks}
            options={NETWORK_OPTIONS}
            onChange={(values) => patch({ networks: values as Network[] })}
          />
          </Space>
        </Field>

        {custom && (
          <Field label={t('IP 过滤模式')}>
            <Radio.Group
              value={spec.ip_filter_mode}
              onChange={(value) => patch({ ip_filter_mode: value as IpFilterMode })}
            >
              <Radio value='blacklist'>{t('黑名单')}</Radio>
              <Radio value='whitelist'>{t('白名单')}</Radio>
            </Radio.Group>
          </Field>
        )}

        {custom && (
          <Field label={t('IP 过滤列表')} hint={t('每行一个 IP 或 CIDR 网段，例如 10.0.0.0/8；白名单为空时全部拒绝')}>
            <Textarea
              value={spec.ip_filter_list.join('\n')}
              placeholder={t('没有特殊需求留空即可')}
              autosize={{ minRows: 2, maxRows: 5 }}
              onChange={(value) =>
                patch({
                  ip_filter_list: value
                    .split('\n')
                    .map((line) => line.trim())
                    .filter((line) => line.length > 0),
                })
              }
            />
          </Field>
        )}

        {custom && (
          <Field label={t('监听地址')} hint={t('没有特殊需求留空即可，填写后地址族需与转发类型一致')}>
            <Input
              value={spec.listen_addr}
              placeholder={t('没有特殊需求留空即可')}
              onChange={(value) => patch({ listen_addr: value })}
            />
          </Field>
        )}

        <Field label={t('监听端口')} hint={t('多个端口用逗号分隔，端口区间用 - 表示，例如 80,22,20000-20010')}>
          <Input
            value={spec.listen_ports}
            placeholder={t('多个端口用,号分割，端口范围用-表示，比如 80,22,20000-20010')}
            onChange={(value) => patch({ listen_ports: value })}
          />
        </Field>

        <Field label={t('目标地址')} hint={t('可以是 IP 或域名')}>
          <Input
            value={spec.target_host}
            placeholder={t('目标地址，可填IP或域名')}
            onChange={(value) => patch({ target_host: value })}
          />
        </Field>

        <Field label={t('目标端口')} hint={t('单个端口表示所有监听端口都转发到它；否则数量需与监听端口一致')}>
          <Input
            value={spec.target_port}
            placeholder={t('目标端口')}
            onChange={(value) => patch({ target_port: value })}
          />
        </Field>

        {custom && (
          <>
            <Field label={t('禁用自身转发检测')}>
              <Switch value={spec.disable_self_check} onChange={(value) => patch({ disable_self_check: value })} />
            </Field>
            <Field label={t('TCP 最大连接数')} hint={t('范围 1-1024')}>
              <InputNumber
                value={spec.max_tcp_connections}
                min={1}
                max={1024}
                onChange={(value) => patch({ max_tcp_connections: Number(value) || 1 })}
              />
            </Field>
            <Field label={t('规则限速（KB/s）')} hint={t('本规则所有 TCP 连接共享，0 表示不限速')}>
              <InputNumber
                value={spec.rate_limit_rule_kbps}
                min={0}
                onChange={(value) => patch({ rate_limit_rule_kbps: Number(value) || 0 })}
              />
            </Field>
            <Field label={t('单连接限速（KB/s）')} hint={t('每个 TCP 连接各自限速，0 表示不限速')}>
              <InputNumber
                value={spec.rate_limit_conn_kbps}
                min={0}
                onChange={(value) => patch({ rate_limit_conn_kbps: Number(value) || 0 })}
              />
            </Field>
            <Field label={t('访问日志保留条数')} hint={t('范围 0-102400，0 表示不保存日志')}>
              <InputNumber
                value={spec.access_log_max}
                min={0}
                max={102400}
                onChange={(value) => patch({ access_log_max: Number(value) || 0 })}
              />
            </Field>
          </>
        )}
      </div>
    </Drawer>
  );
}

/** 表单的一行：左侧标签，右侧控件，可选的提示文字放在控件下方。 */
function Field({ label, hint, children }: { label: string; hint?: string; children: React.ReactNode }) {
  return (
    <div style={{ display: 'flex', alignItems: 'flex-start', marginBottom: 16 }}>
      <div style={{ width: 120, flexShrink: 0, paddingTop: 6, textAlign: 'right', paddingRight: 16 }}>{label}</div>
      <div style={{ flex: 1, minWidth: 0 }}>
        {children}
        {hint && <div style={{ marginTop: 4, fontSize: 12, color: 'var(--td-text-color-placeholder)' }}>{hint}</div>}
      </div>
    </div>
  );
}
