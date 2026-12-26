import 'dart:async';
import 'dart:typed_data';

import 'package:ai_knowledge/core/aether_upload.dart';
import 'package:ai_knowledge/core/api_client.dart';
import 'package:ai_knowledge/core/session.dart';
import 'package:ai_knowledge/features/kb/doc_submit_sheet.dart';
import 'package:ai_knowledge/features/kb/file_picker_service.dart';
import 'package:ai_knowledge/features/kb/kb_repository.dart';
import 'package:crypto/crypto.dart';
import 'package:dio/dio.dart';
import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';
import 'package:flutter_test/flutter_test.dart';

import 'kb_test_helpers.dart';

class _RecordedForm {
  _RecordedForm(this.path, this.fields, this.files);

  final String path;
  final Map<String, String> fields;
  final Map<String, Uint8List> files;
}

class _ApiCall {
  _ApiCall(this.method, this.path, {this.query, this.data});

  final String method;
  final String path;
  final Map<String, dynamic>? query;
  final Object? data;
}

typedef _Handler = Future<Object?> Function(String method, String path, Object? data);

class _FakeApiClient implements ApiClient {
  @override
  Session get session => throw UnimplementedError();

  final List<_RecordedForm> multipart = [];
  final List<_ApiCall> calls = [];

  Future<Object?> Function(_RecordedForm form)? onPreprocess;
  Future<Object?> Function(_RecordedForm form)? onChunk;
  _Handler? onCall;

  @override
  Future<Object?> get(String path, {Map<String, dynamic>? queryParameters}) =>
      _dispatch('GET', path, queryParameters: queryParameters);

  @override
  Future<Object?> post(String path, {Object? data}) =>
      _dispatch('POST', path, data: data);

  @override
  Future<Object?> put(String path, {Object? data}) =>
      _dispatch('PUT', path, data: data);

  @override
  Future<Object?> delete(String path, {Object? data}) =>
      _dispatch('DELETE', path, data: data);

  @override
  Future<Object?> postMultipart(String path, FormData formData) async {
    final fields = <String, String>{
      for (final entry in formData.fields) entry.key: entry.value,
    };
    final files = <String, Uint8List>{};
    for (final entry in formData.files) {
      final bytes = <int>[];
      await for (final part in entry.value.finalize()) {
        bytes.addAll(part);
      }
      files[entry.key] = Uint8List.fromList(bytes);
    }
    final recorded = _RecordedForm(path, fields, files);
    multipart.add(recorded);
    if (path == '/api/v1/app/kb-upload/preprocess') {
      final handler = onPreprocess;
      if (handler != null) return handler(recorded);
    } else if (path == '/api/v1/app/kb-upload/chunk') {
      final handler = onChunk;
      if (handler != null) return handler(recorded);
    }
    throw StateError('unexpected multipart path: $path');
  }

  Future<Object?> _dispatch(
    String method,
    String path, {
    Map<String, dynamic>? queryParameters,
    Object? data,
  }) async {
    calls.add(_ApiCall(method, path, query: queryParameters, data: data));
    final handler = onCall;
    if (handler == null) throw StateError('unexpected $method $path');
    return handler(method, path, data);
  }
}

void main() {
  group('AetherUploadClient', () {
    test('uploads chunks and concatenates to original bytes', () async {
      final api = _FakeApiClient();
      final receivedChunks = <int>[];
      api.onPreprocess = (form) async => {
            'chunk_size': 4,
            'resource_ext': 'md',
            'group_sub_dir': '202612',
            'resource_temp_base_name': 'tmp_abc',
            'saved_path': '',
          };
      api.onChunk = (form) async {
        receivedChunks.addAll(form.files['resource_chunk']!);
        final index = int.parse(form.fields['chunk_index']!);
        return {'saved_path': index == 2 ? 'kb_202612_hash.md' : ''};
      };
      final client = AetherUploadClient(api: api);
      final bytes = Uint8List.fromList([1, 2, 3, 4, 5, 6, 7, 8]);
      final hash = md5.convert(bytes).toString();
      final progress = <int>[];

      final result = await client.upload(
        fileName: 'doc.md',
        bytes: bytes,
        kbId: 'kb123',
        onProgress: (sent, total) => progress.add(sent),
      );

      expect(result.resourceKey, 'kb_202612_hash.md');
      expect(result.filename, 'doc.md');
      expect(result.mime, 'text/markdown');
      expect(result.size, 8);
      expect(result.instant, isFalse);
      expect(progress, [4, 8]);

      expect(api.multipart.length, 3);
      final pre = api.multipart.first;
      expect(pre.path, '/api/v1/app/kb-upload/preprocess');
      expect(pre.fields, {
        'kb_id': 'kb123',
        'resource_name': 'doc.md',
        'resource_size': '8',
        'resource_hash': hash,
      });

      final chunks = api.multipart.skip(1).toList();
      expect(chunks.map((c) => c.path).toSet(), {'/api/v1/app/kb-upload/chunk'});
      expect(chunks.map((c) => c.fields['chunk_index']).toList(), ['1', '2']);
      for (final chunk in chunks) {
        expect(chunk.fields['kb_id'], 'kb123');
        expect(chunk.fields['chunk_total'], '2');
        expect(chunk.fields['resource_temp_basename'], 'tmp_abc');
        expect(chunk.fields['resource_ext'], 'md');
        expect(chunk.fields['group_subdir'], '202612');
        expect(chunk.fields['resource_hash'], hash);
        expect(chunk.files.keys, ['resource_chunk']);
      }
      expect(chunks[0].files['resource_chunk'], [1, 2, 3, 4]);
      expect(chunks[1].files['resource_chunk'], [5, 6, 7, 8]);
      expect(receivedChunks, bytes);
    });

    test('instant hit skips chunk uploads', () async {
      final api = _FakeApiClient();
      api.onPreprocess = (form) async => {
            'saved_path': 'kb_202612_instant.md',
            'resource_ext': 'md',
          };
      final client = AetherUploadClient(api: api);

      final result = await client.upload(
        fileName: 'DOC.MD',
        bytes: Uint8List.fromList([1, 2, 3]),
        kbId: 'kb1',
      );

      expect(result.resourceKey, 'kb_202612_instant.md');
      expect(result.instant, isTrue);
      expect(api.multipart.length, 1);
      expect(api.multipart.single.path, '/api/v1/app/kb-upload/preprocess');
    });

    test('chunk failure propagates readable error and upload can be retried', () async {
      final api = _FakeApiClient();
      api.onPreprocess = (form) async => {
            'chunk_size': 4,
            'resource_ext': 'txt',
            'group_sub_dir': '202612',
            'resource_temp_base_name': 'tmp_retry',
            'saved_path': '',
          };
      var failSecond = true;
      api.onChunk = (form) async {
        final index = int.parse(form.fields['chunk_index']!);
        if (index == 2 && failSecond) {
          throw const ApiException(500, null, '服务分片写入失败');
        }
        return {'saved_path': index == 2 ? 'kb_202612_retry.txt' : ''};
      };
      final client = AetherUploadClient(api: api);
      final bytes = Uint8List.fromList([1, 2, 3, 4, 5, 6, 7, 8]);

      await expectLater(
        client.upload(fileName: 'doc.txt', bytes: bytes, kbId: 'kb1'),
        throwsA(
          isA<ApiException>().having((e) => e.msg, 'msg', '服务分片写入失败'),
        ),
      );
      expect(api.multipart.length, 3);

      failSecond = false;
      final result = await client.upload(
        fileName: 'doc.txt',
        bytes: bytes,
        kbId: 'kb1',
      );
      expect(result.resourceKey, 'kb_202612_retry.txt');
      expect(api.multipart.length, 6);
    });

    test('missing saved_path after all chunks throws UploadException', () async {
      final api = _FakeApiClient();
      api.onPreprocess = (form) async => {
            'chunk_size': 4,
            'resource_ext': 'txt',
            'group_sub_dir': '202612',
            'resource_temp_base_name': 'tmp1',
            'saved_path': '',
          };
      api.onChunk = (form) async => {'saved_path': ''};
      final client = AetherUploadClient(api: api);

      await expectLater(
        client.upload(
          fileName: 'doc.txt',
          bytes: Uint8List.fromList([1, 2, 3, 4]),
          kbId: 'kb1',
        ),
        throwsA(isA<UploadException>()),
      );
    });

    test('preflight rejects bad extension, empty and oversize before any request', () async {
      final api = _FakeApiClient();
      final client = AetherUploadClient(api: api);

      await expectLater(
        client.upload(
          fileName: 'evil.exe',
          bytes: Uint8List.fromList([1]),
          kbId: 'kb1',
        ),
        throwsA(isA<UploadException>()),
      );
      await expectLater(
        client.upload(fileName: 'doc.md', bytes: Uint8List(0), kbId: 'kb1'),
        throwsA(isA<UploadException>()),
      );
      await expectLater(
        client.upload(
          fileName: 'noext',
          bytes: Uint8List.fromList([1]),
          kbId: 'kb1',
        ),
        throwsA(isA<UploadException>()),
      );
      expect(api.multipart, isEmpty);

      final smallLimit = AetherUploadClient(api: api, maxBytes: 8);
      await expectLater(
        smallLimit.upload(
          fileName: 'big.pdf',
          bytes: Uint8List(9),
          kbId: 'kb1',
        ),
        throwsA(isA<UploadException>()),
      );
      expect(api.multipart, isEmpty);
      expect(kUploadMaxBytes, 50 * 1024 * 1024);
      expect(
        () => validateUploadFile('REPORT.PDF', Uint8List.fromList([1])),
        returnsNormally,
      );
    });
  });

  group('HttpKbRepository', () {
    test('file submit preflight rejects unsupported extension before any request', () async {
      final api = _FakeApiClient();
      final repo = HttpKbRepository(api, uploader: AetherUploadClient(api: api));

      await expectLater(
        repo.submitFile(
          'kb1',
          fileName: 'evil.exe',
          bytes: Uint8List.fromList([1, 2, 3]),
        ),
        throwsA(isA<UploadException>()),
      );
      expect(api.multipart, isEmpty);
      expect(api.calls, isEmpty);
    });

    test('file submit uploads chunks then registers file document', () async {
      final api = _FakeApiClient();
      api.onPreprocess = (form) async => {
            'chunk_size': 4,
            'resource_ext': 'md',
            'group_sub_dir': '202612',
            'resource_temp_base_name': 'tmp_file',
            'saved_path': '',
          };
      api.onChunk = (form) async => {
            'saved_path': int.parse(form.fields['chunk_index']!) == 2
                ? 'kb_202612_file.md'
                : '',
          };
      api.onCall = (method, path, data) async {
        expect(method, 'POST');
        expect(path, '/api/v1/app/kbs/kb1/documents');
        return {
          'id': 'doc1',
          'kb_id': 'kb1',
          'title': '手册.md',
          'source_type': 'file',
          'status': 0,
          'error': '',
          'chunk_count': 0,
        };
      };
      final repo = HttpKbRepository(api, uploader: AetherUploadClient(api: api));
      final bytes = Uint8List.fromList([1, 2, 3, 4, 5, 6, 7, 8]);

      final doc = await repo.submitFile('kb1', fileName: '手册.md', bytes: bytes);

      expect(doc.id, 'doc1');
      expect(doc.sourceType, 'file');
      expect(api.multipart.length, 3);
      final call = api.calls.single;
      expect(call.data, {
        'source_type': 'file',
        'upload': {
          'resource_key': 'kb_202612_file.md',
          'filename': '手册.md',
          'mime': 'text/markdown',
          'size': 8,
        },
      });
    });

    test('maps KB endpoints and payloads', () async {
      final api = _FakeApiClient();
      api.onCall = (method, path, data) async {
        if (method == 'GET' && path == '/api/v1/app/kbs') {
          return [
            {
              'id': 'kb1',
              'org_id': 'org1',
              'name': '产品知识库',
              'description': 'desc',
              'embedding_model_id': 'm-emb',
              'status': 1,
            },
          ];
        }
        if (method == 'POST' && path == '/api/v1/app/kbs') {
          return {
            'id': 'kb2',
            'org_id': 'org1',
            'name': '新库',
            'description': '说明',
            'embedding_model_id': 'm-emb',
            'status': 1,
          };
        }
        if (method == 'GET' && path == '/api/v1/app/models') {
          return [
            {
              'id': 'm-emb',
              'model_name': 'text-embedding-3',
              'kind': 'embedding',
              'dimension': 1536,
              'is_default': 1,
            },
            {
              'id': 'm-chat',
              'model_name': 'gpt-4o',
              'kind': 'chat',
              'dimension': 0,
              'is_default': 0,
            },
          ];
        }
        if (method == 'POST' && path == '/api/v1/app/kbs/kb1/reindex') {
          return {'queued': 3};
        }
        return null;
      };
      final repo = HttpKbRepository(api, uploader: AetherUploadClient(api: api));

      final kbs = await repo.listKbs('org1');
      expect(kbs.single.id, 'kb1');
      expect(kbs.single.orgId, 'org1');
      expect(kbs.single.embeddingModelId, 'm-emb');
      expect(api.calls.last.query, {'org_id': 'org1'});

      final models = await repo.fetchModels('org1');
      expect(models.length, 2);
      expect(models.first.isDefault, isTrue);
      expect(models.first.kind, 'embedding');
      expect(api.calls.last.query, {'org_id': 'org1'});

      final created = await repo.createKb(
        orgId: 'org1',
        name: '新库',
        description: '说明',
        embeddingModelId: 'm-emb',
      );
      expect(created.id, 'kb2');
      expect(api.calls.last.method, 'POST');
      expect(api.calls.last.path, '/api/v1/app/kbs');
      expect(api.calls.last.data, {
        'org_id': 'org1',
        'name': '新库',
        'description': '说明',
        'embedding_model_id': 'm-emb',
      });

      await repo.deleteKb('kb1', confirmName: '产品知识库');
      expect(api.calls.last.method, 'DELETE');
      expect(api.calls.last.path, '/api/v1/app/kbs/kb1');
      expect(api.calls.last.data, {'confirm_name': '产品知识库'});

      final queued = await repo.reindexKb('kb1');
      expect(queued, 3);
    });

    test('submits qa/note/url documents and manages documents', () async {
      final api = _FakeApiClient();
      api.onCall = (method, path, data) async {
        if (method == 'GET' && path == '/api/v1/app/kbs/kb1/documents') {
          return {
            'list': [
              {
                'id': 'd1',
                'kb_id': 'kb1',
                'title': '失败文档',
                'source_type': 'qa',
                'status': 4,
                'error': '解析失败',
                'chunk_count': 2,
                'token_count': 40,
                'version': 1,
              },
            ],
            'total': 1,
          };
        }
        if (method == 'POST' && path == '/api/v1/app/kbs/kb1/documents') {
          return {
            'id': 'd2',
            'kb_id': 'kb1',
            'title': '新文档',
            'source_type': (data as Map)['source_type'],
            'status': 0,
          };
        }
        if (method == 'DELETE' && path == '/api/v1/app/documents/d1') return null;
        if (method == 'POST' && path == '/api/v1/app/documents/d1/retry') {
          return {
            'id': 'd1',
            'kb_id': 'kb1',
            'title': '失败文档',
            'source_type': 'qa',
            'status': 0,
          };
        }
        if (method == 'POST' && path == '/api/v1/app/documents/d1/reindex') {
          return {
            'id': 'd1',
            'kb_id': 'kb1',
            'title': '失败文档',
            'source_type': 'qa',
            'status': 0,
          };
        }
        return null;
      };
      final repo = HttpKbRepository(api, uploader: AetherUploadClient(api: api));

      final page = await repo.listDocuments('kb1', page: 2, size: 10, status: 4);
      expect(page.total, 1);
      expect(page.list.single.id, 'd1');
      expect(page.list.single.title, '失败文档');
      expect(page.list.single.status, 4);
      expect(page.list.single.error, '解析失败');
      expect(page.list.single.chunkCount, 2);
      expect(api.calls.last.query, {'page': 2, 'size': 10, 'status': 4});

      await repo.submitQa('kb1', question: ' Q ', answer: ' A ');
      expect(api.calls.last.data, {
        'source_type': 'qa',
        'question': 'Q',
        'answer': 'A',
      });

      await repo.submitNote('kb1', content: ' 正文 ', title: ' 标题 ');
      expect(api.calls.last.data, {
        'source_type': 'note',
        'title': '标题',
        'content': '正文',
      });

      await repo.submitNote('kb1', content: ' 正文 ');
      expect(api.calls.last.data, {
        'source_type': 'note',
        'content': '正文',
      });

      await repo.submitUrl('kb1', url: ' https://example.com/page ');
      expect(api.calls.last.data, {
        'source_type': 'url',
        'url': 'https://example.com/page',
      });

      await repo.deleteDocument('d1');
      expect(api.calls.last.method, 'DELETE');
      expect(api.calls.last.path, '/api/v1/app/documents/d1');

      final retried = await repo.retryDocument('d1');
      expect(retried.status, 0);
      expect(api.calls.last.path, '/api/v1/app/documents/d1/retry');

      final reindexed = await repo.reindexDocument('d1');
      expect(reindexed.id, 'd1');
      expect(api.calls.last.path, '/api/v1/app/documents/d1/reindex');
    });
  });

  group('submit sheet', () {
    Future<FakeFilePicker> pumpSheetHost(
      WidgetTester tester,
      FakeKbRepository kb, {
      PickedFile? file,
    }) async {
      final session = await newTestSession();
      final picker = FakeFilePicker()..next = file;
      await tester.pumpWidget(
        ProviderScope(
          overrides: [
            sessionProvider.overrideWithValue(session),
            kbRepositoryProvider.overrideWithValue(kb),
            filePickerServiceProvider.overrideWithValue(picker),
          ],
          child: MaterialApp(
            home: Builder(
              builder: (context) => Scaffold(
                body: Center(
                  child: ElevatedButton(
                    key: const Key('open_sheet'),
                    onPressed: () => showModalBottomSheet<bool>(
                      context: context,
                      isScrollControlled: true,
                      builder: (_) => const DocSubmitSheet(kbId: 'kb1'),
                    ),
                    child: const Text('open'),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.byKey(const Key('open_sheet')));
      await tester.pumpAndSettle();
      return picker;
    }

    testWidgets('rapid double-tap submit triggers only one upload', (tester) async {
      final kb = FakeKbRepository()..pendingSubmit = Completer<void>();
      await pumpSheetHost(
        tester,
        kb,
        file: PickedFile(name: 'doc.md', bytes: Uint8List.fromList([1, 2, 3, 4])),
      );
      await tester.tap(find.byKey(const Key('doc_pick_file')));
      await tester.pumpAndSettle();
      expect(find.byKey(const Key('doc_picked_file')), findsOneWidget);

      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pump();

      expect(kb.submitFileCalls, 1);
      expect(
        tester
            .widget<FilledButton>(find.byKey(const Key('doc_submit_button')))
            .onPressed,
        isNull,
      );

      kb.pendingSubmit!.complete();
      await tester.pumpAndSettle();
      expect(kb.submitFileCalls, 1);
    });

    testWidgets('leaving while uploading confirms and cancel keeps state',
        (tester) async {
      final kb = FakeKbRepository()..pendingSubmit = Completer<void>();
      await pumpSheetHost(
        tester,
        kb,
        file: PickedFile(name: 'doc.md', bytes: Uint8List.fromList([1, 2, 3, 4])),
      );
      await tester.tap(find.byKey(const Key('doc_pick_file')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const Key('doc_submit_button')));
      await tester.pump();
      expect(find.byKey(const Key('doc_upload_progress')), findsOneWidget);

      await tester.tap(find.byKey(const Key('doc_sheet_close')));
      await tester.pumpAndSettle();
      expect(find.text('正在上传/提交'), findsOneWidget);

      await tester.tap(find.byKey(const Key('doc_leave_cancel')));
      await tester.pump();
      await tester.pump();
      expect(find.byKey(const Key('doc_submit_button')), findsOneWidget);
      expect(kb.submitFileCalls, 1);

      kb.pendingSubmit!.complete();
      await tester.pumpAndSettle();
      expect(kb.submitFileCalls, 1);
    });

    testWidgets('delete document dialog shows title and cancel does not call delete',
        (tester) async {
      final kb = FakeKbRepository()
        ..kbs = [sampleKb()]
        ..documents = [sampleDoc(id: 'd1', title: '产品手册.pdf', chunkCount: 6)];
      final session = await newTestSession();
      final auth = FakeAuthRepository();
      await tester.pumpWidget(
        buildKbApp(
          session: session,
          auth: auth,
          kb: kb,
          initialLocation: '/kbs/kb1',
        ),
      );
      await tester.pumpAndSettle();

      await tester.tap(find.byKey(const Key('doc_delete_d1')));
      await tester.pumpAndSettle();
      expect(find.text('删除文档'), findsOneWidget);
      expect(find.textContaining('产品手册.pdf'), findsWidgets);
      await tester.tap(find.byKey(const Key('doc_delete_cancel')));
      await tester.pumpAndSettle();
      expect(kb.deleteDocCalls, 0);
      await unmount(tester);
    });
  });
}
