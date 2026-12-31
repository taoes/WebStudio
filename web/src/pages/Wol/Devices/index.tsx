import React, { memo, useCallback, useEffect, useState } from 'react';
import { Button, Card, Empty, MessagePlugin, Popconfirm, Space, Tag } from 'tdesign-react';
import { AddIcon, DeleteIcon, EditIcon, PoweroffIcon, RefreshIcon } from 'tdesign-icons-react';
import { deleteWolDevice, listWolDevices, wakeWolDevice, WolDevice } from 'services/wol';
import { useI18n } from 'i18n';
import DeviceForm from './DeviceForm';

/** 设备卡片的外框样式：与安全相关页面的卡片边框保持一致。 */
const ITEM_STYLE: React.CSSProperties = {
  display: 'flex',
  alignItems: 'center',
  justifyContent: 'space-between',
  gap: 16,
  padding: '12px 16px',
  marginBottom: 12,
  border: '1px solid var(--td-component-stroke)',
  borderRadius: 'var(--td-radius-medium)',
};

/**
 * 网络唤醒设备列表页：展示已保存的设备，支持唤醒、编辑与删除。
 * 不展示在线状态：本服务只发送魔术包，无法判断目标主机是否已开机。
 */
export default memo(() => {
  const { t } = useI18n();
  const [devices, setDevices] = useState<WolDevice[]>([]);
  const [warnings, setWarnings] = useState<string[]>([]);
  const [loading, setLoading] = useState(false);
  const [wakingId, setWakingId] = useState<string | undefined>(undefined);
  const [formVisible, setFormVisible] = useState(false);
  const [editing, setEditing] = useState<WolDevice | undefined>(undefined);
  const [formKey, setFormKey] = useState(0);

  /** 重新读取设备列表。 */
  const reload = useCallback(async () => {
    setLoading(true);
    try {
      const res = await listWolDevices();
      setDevices(res.devices);
      setWarnings(res.warnings);
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('读取设备列表失败'));
    } finally {
      setLoading(false);
    }
  }, [t]);

  useEffect(() => {
    reload();
  }, [reload]);

  const openCreate = () => {
    setEditing(undefined);
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  const openEdit = (device: WolDevice) => {
    setEditing(device);
    setFormKey((key) => key + 1);
    setFormVisible(true);
  };

  /** 发送唤醒包。成功时提示实际使用的广播地址，便于确认是否发到了正确的网段。 */
  const handleWake = async (device: WolDevice) => {
    setWakingId(device.id);
    try {
      const res = await wakeWolDevice(device.id);
      MessagePlugin.success(t('唤醒包已发送到：{targets}', { targets: res.targets.join('、') }));
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('发送唤醒包失败'));
    } finally {
      setWakingId(undefined);
    }
  };

  /** 删除设备，成功后刷新列表。 */
  const handleDelete = async (device: WolDevice) => {
    try {
      await deleteWolDevice(device.id);
      MessagePlugin.success(t('设备已删除'));
      await reload();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('删除失败'));
    }
  };

  return (
    <>
      {warnings.map((text) => (
        <Tag key={text} theme='warning' variant='light' style={{ marginBottom: 8, whiteSpace: 'normal' }}>
          {text}
        </Tag>
      ))}
      <Card
        bordered
        title={t('网络唤醒设备列表')}
        actions={
          <Space>
            <Button variant='outline' icon={<RefreshIcon />} onClick={() => reload()}>
              {t('刷新')}
            </Button>
            <Button icon={<AddIcon />} theme='primary' onClick={openCreate}>
              {t('添加设备')}
            </Button>
          </Space>
        }
      >
        {devices.length === 0 && !loading ? (
          <Empty title={t('暂无设备')} description={t('点击「添加设备」，填写网卡 MAC 地址后即可唤醒')} />
        ) : (
          devices.map((device) => (
            <div key={device.id} style={ITEM_STYLE}>
              <div style={{ minWidth: 0, flex: 1 }}>
                <Space size={8} align='center' style={{ marginBottom: 6 }}>
                  <Tag theme='primary' variant='dark'>
                    {device.name}
                  </Tag>
                  {device.macs.map((mac) => (
                    <Tag key={mac} variant='outline'>
                      {mac}
                    </Tag>
                  ))}
                </Space>
                <div style={{ fontSize: 12, color: 'var(--td-text-color-secondary)' }}>
                  {t('广播地址：{ips}', {
                    ips: device.broadcastIps.length > 0 ? device.broadcastIps.join('、') : t('本机所有广播地址'),
                  })}
                  {' · '}
                  {t('端口 {port}', { port: device.port })}
                  {' · '}
                  {t('重复 {repeat} 次', { repeat: device.repeat })}
                </div>
              </div>
              <Space size={8}>
                <Button
                  theme='success'
                  icon={<PoweroffIcon />}
                  loading={wakingId === device.id}
                  disabled={wakingId !== undefined && wakingId !== device.id}
                  onClick={() => handleWake(device)}
                >
                  {t('唤醒')}
                </Button>
                <Button variant='text' theme='primary' icon={<EditIcon />} onClick={() => openEdit(device)}>
                  {t('编辑')}
                </Button>
                <Popconfirm
                  content={t('确认删除设备「{name}」？', { name: device.name })}
                  onConfirm={() => handleDelete(device)}
                >
                  <Button variant='text' theme='danger' icon={<DeleteIcon />}>
                    {t('删除')}
                  </Button>
                </Popconfirm>
              </Space>
            </div>
          ))
        )}
        <DeviceForm
          key={formKey}
          visible={formVisible}
          device={editing}
          onClose={() => setFormVisible(false)}
          onSaved={() => reload()}
        />
      </Card>
    </>
  );
});
