import { useCallback, useEffect, useState } from 'react';
import {
  App, Button, Form, Input, InputNumber, Modal, Popconfirm, Select, Space, Switch, Table, Tag,
} from 'antd';
import ReloadOutlined from '@ant-design/icons/es/icons/ReloadOutlined';
import ThunderboltOutlined from '@ant-design/icons/es/icons/ThunderboltOutlined';
import type { ColumnsType } from 'antd/es/table';
import {
  llmApi, type LlmModel, type LlmModelForm, type LlmModelKind, type LlmModelQuery,
  type LlmProvider, type LlmTestResult,
} from '../../../api/llm';
import Auth from '../../../auth/Auth';
import { useI18n } from '../../../i18n';
import { MODEL_KINDS, modelKindLabel } from './format';

type ModelFormValues = {
  provider_id: string;
  model_name: string;
  kind: LlmModelKind;
  dimension?: number;
  context_length?: number;
  max_output?: number;
  is_default: boolean;
  enabled: boolean;
};

export default function ModelList() {
  const { message } = App.useApp();
  const { t } = useI18n();
  const [form] = Form.useForm<ModelFormValues>();
  const kindValue = Form.useWatch('kind', form);
  const [rows, setRows] = useState<LlmModel[]>([]);
  const [providers, setProviders] = useState<LlmProvider[]>([]);
  const [query, setQuery] = useState<LlmModelQuery>({});
  const [loading, setLoading] = useState(false);
  const [modal, setModal] = useState(false);
  const [editing, setEditing] = useState<LlmModel | null>(null);
  const [saving, setSaving] = useState(false);
  const [testingId, setTestingId] = useState<string | null>(null);

  const load = useCallback(async (q: LlmModelQuery) => {
    setLoading(true);
    try {
      const res = await llmApi.models({
        provider_id: q.provider_id || undefined,
        kind: q.kind || undefined,
        keyword: q.keyword || undefined,
      });
      setRows(res.list);
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => { void load(query); }, [query, load]);
  useEffect(() => { void llmApi.providers().then((r) => setProviders(r.list)).catch(() => {}); }, []);

  const showTest = (r: LlmTestResult) => {
    if (r.ok) message.success(t('llm.test_ok', { ms: r.latency_ms }));
    else message.error(t('llm.test_fail', { ms: r.latency_ms, msg: r.message }));
  };

  const openCreate = () => {
    setEditing(null);
    form.resetFields();
    form.setFieldsValue({
      provider_id: query.provider_id || providers[0]?.id, kind: 'chat',
      is_default: false, enabled: true, context_length: 0, max_output: 0,
    });
    setModal(true);
  };

  const openEdit = (row: LlmModel) => {
    setEditing(row);
    form.resetFields();
    form.setFieldsValue({
      provider_id: row.provider_id, model_name: row.model_name, kind: row.kind,
      dimension: row.kind === 'embedding' ? row.dimension : undefined,
      context_length: row.context_length, max_output: row.max_output,
      is_default: row.is_default === 1, enabled: row.enabled === 1,
    });
    setModal(true);
  };

  const submit = async () => {
    if (saving) return;
    setSaving(true);
    try {
      const v = await form.validateFields().catch(() => null);
      if (!v) return;
      const body: LlmModelForm = {
        provider_id: v.provider_id, model_name: v.model_name.trim(), kind: v.kind,
        dimension: v.kind === 'embedding' ? (v.dimension ?? 0) : 0,
        context_length: v.context_length ?? 0, max_output: v.max_output ?? 0,
        is_default: v.is_default ? 1 : 0, enabled: v.enabled ? 1 : 0,
      };
      if (editing) await llmApi.updateModel(editing.id, body);
      else await llmApi.createModel(body);
      message.success(t('common.saved'));
      setModal(false);
      await load(query);
    } catch {
      // 接口失败保持弹窗，错误由拦截器提示
    } finally {
      setSaving(false);
    }
  };

  const test = async (row: LlmModel) => {
    setTestingId(row.id);
    try {
      showTest(await llmApi.testModel(row.id));
    } finally {
      setTestingId(null);
    }
  };

  const remove = async (row: LlmModel) => {
    await llmApi.removeModel(row.id);
    message.success(t('common.deleted'));
    await load(query);
  };

  const columns: ColumnsType<LlmModel> = [
    { title: t('llm.model_provider'), dataIndex: 'provider_name', width: 150, ellipsis: true },
    { title: t('llm.model_name'), dataIndex: 'model_name', width: 200, ellipsis: true },
    {
      title: t('llm.model_kind'), dataIndex: 'kind', width: 120,
      render: (v: string) => <Tag>{modelKindLabel(t, v)}</Tag>,
    },
    {
      title: t('llm.dimension'), dataIndex: 'dimension', width: 90,
      render: (v: number, r) => (r.kind === 'embedding' ? v : '-'),
    },
    { title: t('llm.context_length'), dataIndex: 'context_length', width: 110 },
    { title: t('llm.max_output'), dataIndex: 'max_output', width: 100 },
    {
      title: t('llm.is_default'), dataIndex: 'is_default', width: 80,
      render: (v: number) => (v === 1 ? <Tag color="blue">{t('llm.is_default')}</Tag> : '-'),
    },
    {
      title: t('field.status'), dataIndex: 'enabled', width: 80,
      render: (v: number) => (
        <Tag color={v === 1 ? 'green' : 'red'}>{v === 1 ? t('common.enabled') : t('common.disabled')}</Tag>
      ),
    },
    {
      title: t('llm.model_refs'), width: 120,
      render: (_, r) => `${r.kb_count} / ${r.org_count}`,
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
              {t('llm.model_test')}
            </Button>
          </Auth>
          <Auth code="kb:model:edit">
            <Button size="small" type="link" onClick={() => openEdit(row)}>{t('common.edit')}</Button>
          </Auth>
          <Auth code="kb:model:remove">
            <Popconfirm
              title={t('llm.model_delete_confirm', { name: row.model_name })}
              description={t('llm.model_delete_desc')}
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
        <Select
          allowClear style={{ width: 200 }} placeholder={t('llm.filter_provider')}
          options={providers.map((p) => ({ value: p.id, label: p.name }))}
          onChange={(v) => setQuery((q) => ({ ...q, provider_id: v || undefined }))}
        />
        <Select
          allowClear style={{ width: 150 }} placeholder={t('llm.filter_kind')}
          options={MODEL_KINDS.map((k) => ({ value: k, label: modelKindLabel(t, k) }))}
          onChange={(v) => setQuery((q) => ({ ...q, kind: v || undefined }))}
        />
        <Input.Search
          placeholder={t('llm.model_name')} allowClear style={{ width: 200 }}
          onSearch={(v) => setQuery((q) => ({ ...q, keyword: v || undefined }))}
        />
        <Button icon={<ReloadOutlined />} onClick={() => void load(query)}>{t('common.refresh')}</Button>
        <Auth code="kb:model:add">
          <Button type="primary" onClick={openCreate}>{t('llm.model_add')}</Button>
        </Auth>
      </Space>
      <Table<LlmModel>
        rowKey="id" size="small" loading={loading} columns={columns} dataSource={rows}
        scroll={{ x: 1300 }} pagination={false}
      />
      <Modal
        title={editing ? t('llm.model_edit', { name: editing.model_name }) : t('llm.model_add')}
        open={modal} onCancel={() => setModal(false)} onOk={() => void submit()}
        confirmLoading={saving} destroyOnHidden width={600}
      >
        <Form<ModelFormValues> form={form} layout="vertical">
          <Form.Item
            name="provider_id" label={t('llm.model_provider')}
            rules={[{ required: true, message: t('llm.provider_required') }]}
          >
            <Select
              placeholder={t('llm.model_provider_placeholder')} showSearch optionFilterProp="label"
              options={providers.map((p) => ({ value: p.id, label: p.name }))}
            />
          </Form.Item>
          <Form.Item
            name="model_name" label={t('llm.model_name')}
            rules={[{ required: true, whitespace: true, message: t('llm.model_name_required') }]}
          >
            <Input maxLength={255} placeholder={t('llm.model_name_placeholder')} />
          </Form.Item>
          <Form.Item name="kind" label={t('llm.model_kind')} rules={[{ required: true }]}>
            <Select options={MODEL_KINDS.map((k) => ({ value: k, label: modelKindLabel(t, k) }))} />
          </Form.Item>
          {kindValue === 'embedding' && (
            <Form.Item
              name="dimension" label={t('llm.dimension')} extra={t('llm.dimension_hint')}
              rules={[{ required: true, message: t('llm.dimension') }]}
            >
              <InputNumber min={1} max={8192} style={{ width: 220 }} />
            </Form.Item>
          )}
          <Space size={24}>
            <Form.Item name="context_length" label={t('llm.context_length')}>
              <InputNumber min={0} max={100000000} style={{ width: 220 }} />
            </Form.Item>
            <Form.Item name="max_output" label={t('llm.max_output')}>
              <InputNumber min={0} max={100000000} style={{ width: 220 }} />
            </Form.Item>
          </Space>
          <Form.Item name="is_default" label={t('llm.is_default')} valuePropName="checked">
            <Switch />
          </Form.Item>
          <Form.Item name="enabled" label={t('llm.model_enabled')} valuePropName="checked">
            <Switch />
          </Form.Item>
        </Form>
      </Modal>
    </>
  );
}
