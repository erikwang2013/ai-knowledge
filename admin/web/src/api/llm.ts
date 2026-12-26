import { http } from './client';

export type LlmProviderKind = 'openai_compatible' | 'anthropic' | 'ollama';
export type LlmModelKind = 'chat' | 'embedding' | 'rerank';

export interface LlmProvider {
  id: string; name: string; kind: LlmProviderKind; base_url: string; enabled: number;
  has_key: boolean; api_key_masked: string; rate_limit_rps: number; max_concurrency: number;
  model_count: number; created_at: string; updated_at: string;
}

export interface LlmProviderForm {
  name: string; kind: LlmProviderKind; base_url: string;
  /** 缺省 = 不改；空串 = 清空；非空 = 换新 */
  api_key?: string;
  enabled: number; rate_limit_rps: number; max_concurrency: number;
}

export interface LlmPresetModel {
  model_name: string; kind: LlmModelKind; dimension: number; context_length: number; max_output: number;
}

export interface LlmPreset {
  key: string; name: string; region: string; kind: LlmProviderKind; base_url: string;
  models: LlmPresetModel[];
}

export interface LlmModel {
  id: string; provider_id: string; provider_name: string; model_name: string; kind: LlmModelKind;
  dimension: number; context_length: number; max_output: number; is_default: number; enabled: number;
  kb_count: number; org_count: number; created_at: string; updated_at: string;
}

export interface LlmModelForm {
  provider_id: string; model_name: string; kind: LlmModelKind;
  dimension?: number; context_length?: number; max_output?: number;
  is_default?: number; enabled?: number;
}

export interface LlmModelQuery { provider_id?: string; kind?: string; keyword?: string }

export interface LlmTestResult {
  ok: boolean; latency_ms: number; message: string;
  provider_id: string; provider_name: string; model_id: string; model_name: string; kind: string;
}

export const llmApi = {
  providers: (keyword?: string) =>
    http.get<{ list: LlmProvider[]; total: number }>('/llm-providers', keyword ? { keyword } : undefined),
  presets: () => http.get<LlmPreset[]>('/llm-providers/presets'),
  createProvider: (data: LlmProviderForm) => http.post<LlmProvider>('/llm-providers', data),
  updateProvider: (id: string, data: LlmProviderForm) => http.put<LlmProvider>(`/llm-providers/${id}`, data),
  removeProvider: (id: string) => http.del<null>(`/llm-providers/${id}`),
  testProvider: (id: string, modelId?: string) =>
    http.post<LlmTestResult>(`/llm-providers/${id}/test`, modelId ? { model_id: modelId } : {}),
  models: (q?: LlmModelQuery) =>
    http.get<{ list: LlmModel[]; total: number }>('/llm-models', q),
  createModel: (data: LlmModelForm) => http.post<LlmModel>('/llm-models', data),
  updateModel: (id: string, data: LlmModelForm) => http.put<LlmModel>(`/llm-models/${id}`, data),
  removeModel: (id: string) => http.del<null>(`/llm-models/${id}`),
  testModel: (id: string) => http.post<LlmTestResult>(`/llm-models/${id}/test`, {}),
};
