import React, { useEffect, useState } from 'react';
import { Dialog, Input, InputNumber, MessagePlugin, Textarea } from 'tdesign-react';
import { createWolDevice, updateWolDevice, WolDevice, WolDeviceSpec } from 'services/wol';
import { useI18n } from 'i18n';
import Field from '../Field';
import {
  isValidIpv4,
  isValidMac,
  NAME_MAX_LENGTH,
  PORT_DEFAULT,
  PORT_MAX,
  PORT_MIN,
  REPEAT_DEFAULT,
  REPEAT_MAX,
  REPEAT_MIN,
  splitTokens,
} from '../shared';

interface DeviceFormProps {
  /** 是否显示弹窗。 */
  visible: boolean;
  /** 编辑的设备；为 undefined 时表示新增。 */
  device?: WolDevice;
  /** 关闭弹窗（取消或保存成功后调用）。 */
  onClose: () => void;
  /** 保存成功后回调，父组件据此刷新列表。 */
  onSaved: () => void;
}

/**
 * 添加或编辑网络唤醒设备的弹窗。
 *
 * 字段与 lucky 的「添加设备」对齐，但不包含第三方平台对接与唤醒包转发开关：
 * 转发需要中继端配合，本服务暂未实现。
 */
export default function DeviceForm({ visible, device, onClose, onSaved }: DeviceFormProps) {
  const { t } = useI18n();
  const isEdit = Boolean(device);
  const [name, setName] = useState('');
  const [macs, setMacs] = useState('');
  const [broadcastIps, setBroadcastIps] = useState('');
  const [port, setPort] = useState<number | undefined>(PORT_DEFAULT);
  const [repeat, setRepeat] = useState<number | undefined>(REPEAT_DEFAULT);
  const [submitting, setSubmitting] = useState(false);

  // 每次打开时用当前设备回填；新增时恢复缺省值。
  useEffect(() => {
    if (visible) {
      setName(device?.name ?? '');
      setMacs(device?.macs.join('\n') ?? '');
      setBroadcastIps(device?.broadcastIps.join('\n') ?? '');
      setPort(device?.port ?? PORT_DEFAULT);
      setRepeat(device?.repeat ?? REPEAT_DEFAULT);
    }
  }, [visible, device]);

  /** 前端校验，通过后返回待提交的参数；不通过时给出提示并返回 undefined。 */
  const buildSpec = (): WolDeviceSpec | undefined => {
    if (name.trim().length > NAME_MAX_LENGTH) {
      MessagePlugin.warning(t('设备名称不能超过 {max} 个字符', { max: NAME_MAX_LENGTH }));
      return undefined;
    }
    const macList = splitTokens(macs);
    if (macList.length === 0) {
      MessagePlugin.warning(t('请填写至少一个网卡 MAC 地址'));
      return undefined;
    }
    const badMac = macList.find((mac) => !isValidMac(mac));
    if (badMac) {
      MessagePlugin.warning(t('MAC 地址格式不正确：{mac}', { mac: badMac }));
      return undefined;
    }
    const badIp = splitTokens(broadcastIps).find((ip) => !isValidIpv4(ip));
    if (badIp) {
      MessagePlugin.warning(t('广播地址不是合法的 IPv4 地址：{ip}', { ip: badIp }));
      return undefined;
    }
    if (port === undefined || port < PORT_MIN || port > PORT_MAX) {
      MessagePlugin.warning(t('端口必须在 {min} 到 {max} 之间', { min: PORT_MIN, max: PORT_MAX }));
      return undefined;
    }
    if (repeat === undefined || repeat < REPEAT_MIN || repeat > REPEAT_MAX) {
      MessagePlugin.warning(t('重复次数必须在 {min} 到 {max} 之间', { min: REPEAT_MIN, max: REPEAT_MAX }));
      return undefined;
    }
    return {
      name: name.trim(),
      macs,
      broadcastIps,
      port,
      repeat,
    };
  };

  /** 校验并保存。 */
  const handleSubmit = async () => {
    const spec = buildSpec();
    if (!spec) {
      return;
    }
    setSubmitting(true);
    try {
      if (device) {
        await updateWolDevice(device.id, spec);
        MessagePlugin.success(t('设备已保存'));
      } else {
        await createWolDevice(spec);
        MessagePlugin.success(t('设备已添加'));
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
      header={t(isEdit ? '编辑设备' : '添加设备')}
      visible={visible}
      width={560}
      confirmBtn={{ content: t(isEdit ? '保存' : '添加'), loading: submitting }}
      cancelBtn={t('取消')}
      onConfirm={handleSubmit}
      onClose={onClose}
      onCancel={onClose}
      destroyOnClose
    >
      <div style={{ paddingRight: 8 }}>
        <Field label={t('设备名称')} hint={t('可选，留空时使用第一个 MAC 地址')}>
          <Input value={name} maxlength={NAME_MAX_LENGTH} onChange={(value) => setName(String(value))} />
        </Field>
        <Field label={t('网卡MAC')} hint={t('每行一个，支持用空格、逗号或分号分隔，例如 ea:75:7a:03:5b:c3')}>
          <Textarea value={macs} autosize={{ minRows: 2, maxRows: 5 }} onChange={(value) => setMacs(String(value))} />
        </Field>
        <Field
          label={t('魔术包广播地址')}
          hint={t('可选。留空时向本机所有广播地址发送；填写时只发送到与本机网段匹配的地址')}
        >
          <Textarea
            value={broadcastIps}
            placeholder='192.168.1.255'
            autosize={{ minRows: 2, maxRows: 5 }}
            onChange={(value) => setBroadcastIps(String(value))}
          />
        </Field>
        <Field label={t('端口')} hint={t('魔术包发送的 UDP 端口，常用 9 或 7')}>
          <InputNumber
            value={port}
            min={PORT_MIN}
            max={PORT_MAX}
            theme='column'
            onChange={(value) => setPort(typeof value === 'number' ? value : undefined)}
          />
        </Field>
        <Field label={t('重复次数')} hint={t('每个 MAC 的发送轮数，每轮之间间隔约 100 毫秒')}>
          <InputNumber
            value={repeat}
            min={REPEAT_MIN}
            max={REPEAT_MAX}
            theme='column'
            onChange={(value) => setRepeat(typeof value === 'number' ? value : undefined)}
          />
        </Field>
      </div>
    </Dialog>
  );
}
