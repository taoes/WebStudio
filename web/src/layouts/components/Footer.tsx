import React from 'react';
import { Layout, Row } from 'tdesign-react';
import { useAppSelector } from 'modules/store';
import { selectGlobal } from 'modules/global';
import { useI18n } from 'i18n';

const { Footer: TFooter } = Layout;

const Footer = () => {
  const globalState = useAppSelector(selectGlobal);
  const { t } = useI18n();
  if (!globalState.showFooter) {
    return null;
  }

  return (
    <TFooter>
      <Row justify='center'>{t('WebStudio © {year}', { year: new Date().getFullYear() })}</Row>
    </TFooter>
  );
};

export default React.memo(Footer);
