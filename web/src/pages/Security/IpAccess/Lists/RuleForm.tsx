import React, { useEffect, useState } from 'react';
import { Dialog, Input, MessagePlugin } from 'tdesign-react';
import { addIpRule, IpRule, IpRuleKind, IpRuleSpec, updateIpRule } from 'services/ipaccess';
import { useI18n } from 'i18n';
import Field from '../../Field';
import { isValidIpOrCidr } from '../shared';

/** 备注的最大长度，与服务端保持一致。 */
const REMARK_MAX_LENGTH = 64;

/** 新增弹窗标题的中文原文，按名单种类区分。 */
const ADD_TITLES: Record<IpRuleKind, string> = {
  whitelist: '添加白名单',
  blacklist: '添加黑名单',
};

interface RuleFormProps {
  /** 是否显示弹窗。 */
  visible: boolean;
  /** 名单种类，决定接口路径。 */
  kind: IpRuleKind;
  /** 编辑的规则；为 undefined 时表示新增。 */
  rule?: IpRule;
  /** 关闭弹窗（取消或保存成功后调用）。 */
  onClose: () => void;
  /** 保存成功后回调，父组件据此刷新列表。 */
  onSaved: () => void;
}

/**
 * 白名单或黑名单规则的新增与编辑弹窗。
 * 前端先校验 IP 或网段的格式给出即时提示，服务端仍会做最终校验。
 */
export default function RuleForm({ visible, kind, rule, onClose, onSaved }: RuleFormProps) {
  const { t } = useI18n();
  const isEdit = Boolean(rule);
  const [ip, setIp] = useState('');
  const [remark, setRemark] = useState('');
  const [submitting, setSubmitting] = useState(false);

  // 每次打开时用当前规则回填；新增时清空。
  useEffect(() => {
    if (visible) {
      setIp(rule?.ip ?? '');
      setRemark(rule?.remark ?? '');
    }
  }, [visible, rule]);

  /** 校验并保存。 */
  const handleSubmit = async () => {
    const spec: IpRuleSpec = { ip: ip.trim(), remark: remark.trim() };
    if (!spec.ip) {
      MessagePlugin.warning(t('请填写 IP 或网段'));
      return;
    }
    if (!isValidIpOrCidr(spec.ip)) {
      MessagePlugin.warning(t('请输入正确的 IP 地址或网段，例如 192.168.1.10 或 10.0.0.0/8'));
      return;
    }
    setSubmitting(true);
    try {
      if (rule) {
        await updateIpRule(kind, rule.id, spec);
        MessagePlugin.success(t('规则已保存'));
      } else {
        await addIpRule(kind, spec);
        MessagePlugin.success(t('规则已添加'));
      }
      onSaved();
      onClose();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('保存失败'));
    } finally {
      setSubmitting(false);
    }
  };

  return (
    <Dialog
      header={t(isEdit ? '编辑规则' : ADD_TITLES[kind])}
      visible={visible}
      width={520}
      confirmBtn={{ content: t(isEdit ? '保存' : '添加'), loading: submitting }}
      cancelBtn={t('取消')}
      onConfirm={handleSubmit}
      onClose={onClose}
      onCancel={onClose}
      destroyOnClose
    >
      <div style={{ paddingRight: 8 }}>
        <Field label={t('IP 或网段')} hint={t('示例 192.168.1.10 或 10.0.0.0/8，支持 IPv6')}>
          <Input value={ip} placeholder='192.168.1.10' onChange={(value) => setIp(String(value))} />
        </Field>
        <Field label={t('备注')} hint={t('可选，最多 64 个字')}>
          <Input value={remark} maxlength={REMARK_MAX_LENGTH} onChange={(value) => setRemark(String(value))} />
        </Field>
      </div>
    </Dialog>
  );
}
