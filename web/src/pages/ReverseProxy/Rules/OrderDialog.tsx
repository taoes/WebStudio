import React, { useEffect, useState } from 'react';
import { Button, Dialog, MessagePlugin, Space } from 'tdesign-react';
import { ArrowDownIcon, ArrowUpIcon } from 'tdesign-icons-react';
import { useI18n } from 'i18n';
import { reorderRules, RuleView } from 'services/webservice';
import Style from './rules.module.less';

interface IOrderDialogProps {
  /** 是否显示弹窗。 */
  visible: boolean;
  /** 当前规则列表（按现有顺序）。 */
  rules: RuleView[];
  /** 关闭弹窗。 */
  onClose: () => void;
  /** 保存成功后回调，传入服务端返回的新列表。 */
  onSaved: (list: RuleView[]) => void;
}

/**
 * 调整规则顺序的弹窗：用上移、下移按钮改变顺序，保存后由服务端持久化。
 * 顺序决定规则在列表中的展示位置。弹窗打开时复制一份列表，取消不影响页面数据。
 */
export default function OrderDialog({ visible, rules, onClose, onSaved }: IOrderDialogProps) {
  const { t } = useI18n();
  const [items, setItems] = useState<RuleView[]>([]);
  const [saving, setSaving] = useState(false);

  // 每次打开时以当前列表为基准重新开始编辑。
  useEffect(() => {
    if (visible) {
      setItems(rules);
    }
  }, [visible, rules]);

  /** 把第 index 项与相邻项交换位置。 */
  const move = (index: number, delta: number) => {
    const target = index + delta;
    if (target < 0 || target >= items.length) {
      return;
    }
    const next = [...items];
    [next[index], next[target]] = [next[target], next[index]];
    setItems(next);
  };

  const handleSave = async () => {
    setSaving(true);
    try {
      const list = await reorderRules(items.map((rule) => rule.id));
      MessagePlugin.success(t('顺序已保存'));
      onSaved(list);
      onClose();
    } catch (err) {
      MessagePlugin.error(err instanceof Error ? err.message : t('保存顺序失败'));
    } finally {
      setSaving(false);
    }
  };

  return (
    <Dialog
      header={t('调整规则顺序')}
      visible={visible}
      width={520}
      onClose={onClose}
      destroyOnClose
      confirmBtn={{ content: t('保存顺序'), loading: saving }}
      cancelBtn={t('取消')}
      onConfirm={handleSave}
    >
      <ul className={Style.orderList}>
        {items.map((rule, index) => (
          <li key={rule.id} className={Style.orderItem}>
            <span className={Style.orderIndex}>{index + 1}</span>
            <span className={Style.orderName}>{rule.name || rule.id}</span>
            <Space size={4}>
              <Button
                size='small'
                variant='text'
                shape='square'
                disabled={index === 0}
                title={t('上移')}
                icon={<ArrowUpIcon />}
                onClick={() => move(index, -1)}
              />
              <Button
                size='small'
                variant='text'
                shape='square'
                disabled={index === items.length - 1}
                title={t('下移')}
                icon={<ArrowDownIcon />}
                onClick={() => move(index, 1)}
              />
            </Space>
          </li>
        ))}
      </ul>
    </Dialog>
  );
}
