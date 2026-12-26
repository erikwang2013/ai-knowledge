import type { LlmModelKind, LlmProviderKind } from '../../../api/llm';
import type { TFunc } from '../../../i18n';

export const KIND_OPTIONS: LlmProviderKind[] = ['openai_compatible', 'anthropic', 'ollama'];
export const MODEL_KINDS: LlmModelKind[] = ['chat', 'embedding', 'rerank'];

export function providerKindLabel(t: TFunc, k: string): string {
  if (k === 'openai_compatible') return t('llm.kind_openai_compatible');
  if (k === 'anthropic') return t('llm.kind_anthropic');
  if (k === 'ollama') return t('llm.kind_ollama');
  return k;
}

export function modelKindLabel(t: TFunc, k: string): string {
  if (k === 'chat') return t('llm.model_kind_chat');
  if (k === 'embedding') return t('llm.model_kind_embedding');
  if (k === 'rerank') return t('llm.model_kind_rerank');
  return k;
}
