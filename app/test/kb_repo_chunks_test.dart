import 'package:ai_knowledge/core/api_client.dart';
import 'package:ai_knowledge/features/kb/kb_repository.dart';
import 'package:flutter_test/flutter_test.dart';

import 'fake_api_client.dart';

Map<String, dynamic> _chunkJson({
  String id = 'c1',
  Object enabled = true,
  Object tokenCount = 12,
}) =>
    {
      'id': id,
      'ordinal': '2',
      'content': '分块内容',
      'heading_path': '第一章 / 概述',
      'token_count': tokenCount,
      'enabled': enabled,
      'content_hash': 'h-$id',
    };

void main() {
  group('HttpKbRepository 分块与检索测试', () {
    test('listChunks sends page/size and parses tolerant fields', () async {
      final api = FakeApiClient()
        ..onCall = (method, path, data) async => {
              'list': [
                _chunkJson(id: 'c1', enabled: 1, tokenCount: '12'),
                _chunkJson(id: 'c2', enabled: 0),
              ],
              'total': '2',
            };
      final repo = HttpKbRepository(api);
      final page = await repo.listChunks('d1', page: 2, size: 20);
      expect(api.calls.single.method, 'GET');
      expect(api.calls.single.path, '/api/v1/app/documents/d1/chunks');
      expect(api.calls.single.query, {'page': 2, 'size': 20});
      expect(page.total, 2);
      expect(page.list.first.ordinal, 2);
      expect(page.list.first.tokenCount, 12);
      expect(page.list.first.enabled, isTrue);
      expect(page.list.last.enabled, isFalse);
      expect(page.list.first.contentHash, 'h-c1');
      expect(page.list.first.headingPath, '第一章 / 概述');
    });

    test('createChunk sends trimmed content and optional heading_path', () async {
      final api = FakeApiClient()
        ..onCall = (method, path, data) async => _chunkJson(id: 'c-new');
      final repo = HttpKbRepository(api);
      final created = await repo.createChunk('d1', content: '  新内容  ');
      expect(api.calls.last.method, 'POST');
      expect(api.calls.last.path, '/api/v1/app/documents/d1/chunks');
      expect(api.calls.last.data, {'content': '新内容'});
      expect(created.id, 'c-new');

      await repo.createChunk('d1', content: '新内容', headingPath: '  第二章  ');
      expect(api.calls.last.data, {'content': '新内容', 'heading_path': '第二章'});
    });

    test('updateChunk sends expected_content_hash; enabled sends bool; delete path', () async {
      final api = FakeApiClient()
        ..onCall = (method, path, data) async => _chunkJson(id: 'c1');
      final repo = HttpKbRepository(api);
      await repo.updateChunk('c1', content: ' 新内容 ', expectedContentHash: 'h-old');
      expect(api.calls.last.method, 'PUT');
      expect(api.calls.last.path, '/api/v1/app/chunks/c1');
      expect(api.calls.last.data, {
        'content': '新内容',
        'expected_content_hash': 'h-old',
      });

      await repo.setChunkEnabled('c1', enabled: false);
      expect(api.calls.last.method, 'PUT');
      expect(api.calls.last.path, '/api/v1/app/chunks/c1/enabled');
      expect(api.calls.last.data, {'enabled': false});

      await repo.deleteChunk('c1');
      expect(api.calls.last.method, 'DELETE');
      expect(api.calls.last.path, '/api/v1/app/chunks/c1');
    });

    test('retrieveTest sends top_k only when provided and parses results/timings',
        () async {
      final api = FakeApiClient()
        ..onCall = (method, path, data) async => {
              'results': [
                {
                  'chunk_id': 'c1',
                  'doc_id': 'd1',
                  'doc_title': '产品手册.pdf',
                  'content': '片段',
                  'heading_path': '第一章',
                  'score': 0.87654,
                },
              ],
              'timings': {
                'embed_ms': 12,
                'search_ms': 34,
                'fetch_ms': 5,
                'total_ms': 51,
              },
            };
      final repo = HttpKbRepository(api);
      final res = await repo.retrieveTest('kb1', query: '  如何重置  ', topK: 10);
      expect(api.calls.last.method, 'POST');
      expect(api.calls.last.path, '/api/v1/app/kbs/kb1/retrieve-test');
      expect(api.calls.last.data, {'query': '如何重置', 'top_k': 10});
      expect(res.results.single.score, 0.87654);
      expect(res.results.single.docTitle, '产品手册.pdf');
      expect(res.results.single.headingPath, '第一章');
      expect(res.timings.embedMs, 12);
      expect(res.timings.searchMs, 34);
      expect(res.timings.fetchMs, 5);
      expect(res.timings.totalMs, 51);

      await repo.retrieveTest('kb1', query: '密码');
      expect(api.calls.last.data, {'query': '密码'});
      expect((api.calls.last.data as Map).containsKey('top_k'), isFalse);
    });

    test('kbErrorMessage maps chunk conflict and retrieval config errors', () {
      expect(
        kbErrorMessage(const ApiException(409, 'chunk.version_conflict', 'x')),
        '分块内容已被修改，请刷新后重试',
      );
      expect(
        kbErrorMessage(
          const ApiException(400, 'retrieval.invalid_config', 'top_k 不能超过 100'),
        ),
        'top_k 不能超过 100',
      );
      expect(kbErrorMessage(Exception('boom')), '网络错误，请检查网络后重试');
    });
  });
}
