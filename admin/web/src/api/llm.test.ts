import { beforeEach, describe, expect, it, vi } from 'vitest';

const { get, post, put, del } = vi.hoisted(() => ({
  get: vi.fn(), post: vi.fn(), put: vi.fn(), del: vi.fn(),
}));
vi.mock('./client', () => ({ http: { get, post, put, del } }));

import { llmApi } from './llm';

beforeEach(() => {
  get.mockReset();
  post.mockReset();
  put.mockReset();
  del.mockReset();
});

describe('llmApi', () => {
  it('lists providers and presets', () => {
    llmApi.providers('openai');
    llmApi.presets();
    expect(get).toHaveBeenCalledWith('/llm-providers', { keyword: 'openai' });
    expect(get).toHaveBeenCalledWith('/llm-providers/presets');
  });

  it('CRUD and connectivity paths', () => {
    llmApi.createProvider({ name: 'x', kind: 'openai_compatible', base_url: 'https://x/v1', enabled: 1, rate_limit_rps: 0, max_concurrency: 0 });
    llmApi.updateProvider('p1', { name: 'y', kind: 'anthropic', base_url: 'https://x/v1', api_key: '', enabled: 1, rate_limit_rps: 0, max_concurrency: 0 });
    llmApi.removeProvider('p1');
    llmApi.testProvider('p1');
    llmApi.testProvider('p1', 'm1');
    expect(post).toHaveBeenCalledWith('/llm-providers', expect.objectContaining({ name: 'x' }));
    expect(put).toHaveBeenCalledWith('/llm-providers/p1', expect.objectContaining({ api_key: '' }));
    expect(del).toHaveBeenCalledWith('/llm-providers/p1');
    expect(post).toHaveBeenCalledWith('/llm-providers/p1/test', {});
    expect(post).toHaveBeenCalledWith('/llm-providers/p1/test', { model_id: 'm1' });
  });

  it('model list filters and CRUD', () => {
    llmApi.models({ provider_id: 'p1', kind: 'embedding' });
    llmApi.createModel({ provider_id: 'p1', model_name: 'emb', kind: 'embedding', dimension: 1024 });
    llmApi.updateModel('m1', { provider_id: 'p1', model_name: 'emb', kind: 'embedding', dimension: 768 });
    llmApi.removeModel('m1');
    llmApi.testModel('m1');
    expect(get).toHaveBeenCalledWith('/llm-models', { provider_id: 'p1', kind: 'embedding' });
    expect(post).toHaveBeenCalledWith('/llm-models', expect.objectContaining({ dimension: 1024 }));
    expect(put).toHaveBeenCalledWith('/llm-models/m1', expect.objectContaining({ dimension: 768 }));
    expect(del).toHaveBeenCalledWith('/llm-models/m1');
    expect(post).toHaveBeenCalledWith('/llm-models/m1/test', {});
  });
});
