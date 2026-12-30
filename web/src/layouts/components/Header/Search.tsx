import React from 'react';
import { Input } from 'tdesign-react';
import { SearchIcon } from 'tdesign-icons-react';
import { useI18n } from 'i18n';
import Style from './Search.module.less';

const Search = () => {
  const { t } = useI18n();
  return <Input className={Style.panel} prefixIcon={<SearchIcon />} placeholder={t('请输入搜索内容')} />;
};

export default React.memo(Search);
