import { Tabs, Typography } from 'antd';
import { useI18n } from '../../../i18n';
import ModelList from './models';
import ProviderList from './providers';

export default function ModelPage() {
  const { t } = useI18n();
  return (
    <>
      <Typography.Paragraph type="secondary" style={{ marginBottom: 12 }}>{t('llm.hint')}</Typography.Paragraph>
      <Tabs
        items={[
          { key: 'providers', label: t('llm.tab_providers'), children: <ProviderList /> },
          { key: 'models', label: t('llm.tab_models'), children: <ModelList /> },
        ]}
      />
    </>
  );
}
