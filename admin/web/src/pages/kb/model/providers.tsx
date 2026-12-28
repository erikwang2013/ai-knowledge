import { useCallback, useEffect, useState } from 'react';
import {
  App, Button, Checkbox, Form, Input, InputNumber, Modal, Popconfirm, Select, Space, Switch, Table, Tag, Typography,
} from 'antd';
import ReloadOutlined from '@ant-design/icons/es/icons/ReloadOutlined';
import ThunderboltOutlined from '@ant-design/icons/es/icons/ThunderboltOutlined';
import type { ColumnsType } from 'antd/es/table';
import {
  llmApi, type LlmPreset, type LlmProvider, type LlmProviderForm, type LlmProviderKind, type LlmTestResult,
} from '../../../api/llm';
import Auth from '../../../auth/Auth';
import { useI18n } from '../../../i18n';
import { KIND_OPTIONS, providerKindLabel } from './format';

type ProviderFormValues = {
  preset_key?: string;
  name: string;
  kind: LlmProviderKind;
  base_url: string;
  api_key?: string;
  clear_key?: boolean;
  enabled: boolean;
  rate_limit_rps?: number;
  max_concurrency?: number;
};

export default function ProviderList() {
  const { message } = App.useApp();
  const { t } = useI18n();
  const [form] = Form.useForm<ProviderFormValues>();
  const [rows, setRows] = useState<LlmProvider[]>([]);
  const [presets, setPresets] = useState<LlmPreset[]>([]);
  const [keyword, setKeyword] = useState('');
  const [loading, setLoading] = useState(false);
  const [modal, setModal] = useState(false);
  const [editing, setEditing] = useState<LlmProvider | null>(null);
  const [saving, setSaving] = useState(false);
  const [testingId, setTestingId] = useState<string | null>(null);

  const load = useCallback(async (kw: string) => {
    setLoading(true);
    try {
      const res = await llmApi.providers(kw.trim() || undefined);
      setRows(res.list);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => { void load(''); }, [load]);
  useEffect(() => { void llmApi.presets().then(setPresets).catch(() => {}); }, []);

  const showTest = (r: LlmTestResult) => {
    if (r.ok) message.success(t('llm.test_ok', { ms: r.latency_ms }));
    else message.error(t('llm.test_fail', { ms: r.latency_ms, msg: r.message }));
  };

  const openCreate = () => {
    setEditing(null);
    form.resetFields();
    form.setFieldsValue({ kind: 'openai_compatible', enabled: true, rate_limit_rps: 0, max_concurrency: 0 });
    setModal(true);
  };

  const openEdit = (row: LlmProvider) => {
    setEditing(row);
    form.resetFields();
    form.setFieldsValue({
      name: row.name, kind: row.kind, base_url: row.base_url, enabled: row.enabled === 1,
      rate_limit_rps: row.rate_limit_rps, max_concurrency: row.max_concurrency, api_key: undefined, clear_key: false,
    });
    setModal(true);
  };

  const applyPreset = (key?: string) => {
    const p = presets.find((x) => x.key === key);
    if (!p) return;
    form.setFieldsValue({
      name: p.name, kind: p.kind, base_url: p.base_url, rate_limit_rps: 0, max_concurrency: 0,
    });
    message.info(t('llm.provider_preset_loaded', { name: p.name }));
  };

  const submit = async () => {
    if (saving) return;
    setSaving(true);
    try {
      const v = await form.validateFields().catch(() => null);
      if (!v) return;
      const body: LlmProviderForm = {
        name: v.name.trim(), kind: v.kind, base_url: v.base_url.trim(), enabled: v.enabled ? 1 : 0,
        rate_limit_rps: v.rate_limit_rps ?? 0, max_concurrency: v.max_concurrency ?? 0,
      };
      if (v.clear_key) body.api_key = '';
      else if (v.api_key?.trim()) body.api_key = v.api_key.trim();
      if (editing) await llmApi.updateProvider(editing.id, body);
      else await llmApi.createProvider(body);
      message.success(t('common.saved'));
      setModal(false);
      await load(keyword);
    } catch {
      // 接口失败保持弹窗，错误由拦截器提示
    } finally {
      setSaving(false);
    }
  };

  const test = async (row: LlmProvider) => {
    setTestingId(row.id);
    try {
      showTest(await llmApi.testProvider(row.id));
    } finally {
      setTestingId(null);
    }
  };

  const remove = async (row: LlmProvider) => {
    await llmApi.removeProvider(row.id);
    message.success(t('common.deleted'));
    await load(keyword);
  };

  const columns: ColumnsType<LlmProvider> = [
    { title: t('llm.provider_name'), dataIndex: 'name', width: 180, ellipsis: true },
    {
      title: t('llm.provider_kind'), dataIndex: 'kind', width: 150,
      render: (v: string) => <Tag>{providerKindLabel(t, v)}</Tag>,
    },
    { title: t('llm.provider_base_url'), dataIndex: 'base_url', ellipsis: true },
    {
      title: t('llm.provider_api_key'), dataIndex: 'api_key_masked', width: 150,
      render: (v: string, row) => (row.has_key ? <Typography.Text code>{v}</Typography.Text> : '-'),
    },
    { title: t('llm.provider_model_count'), dataIndex: 'model_count', width: 80 },
    {
      title: t('field.status'), dataIndex: 'enabled', width: 80,
      render: (v: number) => (
        <Tag color={v === 1 ? 'green' : 'red'}>{v === 1 ? t('common.enabled') : t('common.disabled')}</Tag>
      ),
    },
    {
      title: t('common.actions'), width: 230, fixed: 'right',
      render: (_, row) => (
        <Space size={4}>
          <Auth code="kb:model:test">
            <Button
              size="small" type="link" icon={<ThunderboltOutlined />}
              loading={testingId === row.id} onClick={() => void test(row)}
            >
              {t('llm.provider_test')}
            </Button>
          </Auth>
          <Auth code="kb:model:edit">
            <Button size="small" type="link" onClick={() => openEdit(row)}>{t('common.edit')}</Button>
          </Auth>
          <Auth code="kb:model:remove">
            <Popconfirm
              title={t('llm.provider_delete_confirm', { name: row.name })}
              description={t('llm.provider_delete_desc')}
              onConfirm={() => void remove(row)}
            >
              <Button size="small" type="link" danger>{t('common.delete')}</Button>
            </Popconfirm>
          </Auth>
        </Space>
      ),
    },
  ];

  return (
    <>
      <Space style={{ marginBottom: 12 }} wrap>
        <Input.Search
          placeholder={t('llm.provider_name')} allowClear style={{ width: 200 }}
          onSearch={(v) => { setKeyword(v); void load(v); }}
        />
        <Button icon={<ReloadOutlined />} onClick={() => void load(keyword)}>{t('common.refresh')}</Button>
        <Auth code="kb:model:add">
          <Button type="primary" onClick={openCreate}>{t('llm.provider_add')}</Button>
        </Auth>
      </Space>
      <Table<LlmProvider>
        rowKey="id" size="small" loading={loading} columns={columns} dataSource={rows}
        scroll={{ x: 1150 }} pagination={false}
      />
      <Modal
        title={editing ? t('llm.provider_edit', { name: editing.name }) : t('llm.provider_add')}
        open={modal} onCancel={() => setModal(false)} onOk={() => void submit()}
        confirmLoading={saving} destroyOnHidden width={600}
      >
        <Form<ProviderFormValues> form={form} layout="vertical">
          {!editing && (
            <Form.Item name="preset_key" label={t('llm.provider_preset')}>
              <Select
                allowClear showSearch optionFilterProp="label"
                placeholder={t('llm.provider_preset_placeholder')}
                onChange={(v) => applyPreset(v)}
                options={presets.map((p) => ({
                  value: p.key,
                  label: `${p.name}（${t(p.region === 'domestic' ? 'llm.region_domestic' : p.region === 'local' ? 'llm.region_local' : 'llm.region_international')}）`,
                }))}
              />
            </Form.Item>
          )}
          <Form.Item
            name="name" label={t('llm.provider_name')}
            rules={[{ required: true, whitespace: true, message: t('llm.provider_name_required') }]}
          >
            <Input maxLength={128} />
          </Form.Item>
          <Form.Item name="kind" label={t('llm.provider_kind')} rules={[{ required: true }]}>
            <Select options={KIND_OPTIONS.map((k) => ({ value: k, label: providerKindLabel(t, k) }))} />
          </Form.Item>
          <Form.Item
            name="base_url" label={t('llm.provider_base_url')}
            rules={[
              { required: true, whitespace: true, message: t('validate.required', { field: t('llm.provider_base_url') }) },
              { pattern: /^https?:\/\//i, message: t('llm.provider_url_rule') },
            ]}
          >
            <Input maxLength={512} placeholder={t('llm.provider_base_url_placeholder')} />
          </Form.Item>
          <Form.Item
            name="api_key" label={t('llm.provider_api_key')}
            extra={editing?.has_key
              ? t('llm.provider_key_set', { masked: editing.api_key_masked })
              : t('llm.provider_key_unset')}
          >
            <Input.Password autoComplete="new-password" placeholder={t('llm.provider_key_placeholder')} />
          </Form.Item>
          {editing?.has_key && (
            <Form.Item name="clear_key" valuePropName="checked">
              <Checkbox>{t('llm.provider_clear_key')}</Checkbox>
            </Form.Item>
          )}
          <Form.Item name="enabled" label={t('llm.provider_enabled')} valuePropName="checked">
            <Switch />
          </Form.Item>
          <Space size={24}>
            <Form.Item name="rate_limit_rps" label={t('llm.provider_rps')}>
              <InputNumber min={0} max={1000000} style={{ width: 220 }} />
            </Form.Item>
            <Form.Item name="max_concurrency" label={t('llm.provider_concurrency')}>
              <InputNumber min={0} max={1000000} style={{ width: 220 }} />
            </Form.Item>
          </Space>
        </Form>
      </Modal>
    </>
  );
}
