import 'dart:convert';
import 'dart:typed_data';

import 'package:ai_knowledge/core/api_client.dart';
import 'package:ai_knowledge/core/server_config.dart';
import 'package:ai_knowledge/core/session.dart';
import 'package:dio/dio.dart';
import 'package:flutter_test/flutter_test.dart';

class _MemoryServerUrlStore implements ServerUrlStore {
  String? value;

  @override
  Future<String?> read() async => value;

  @override
  Future<void> write(String url) async {
    value = url;
  }
}

class _MemoryTokenStore implements TokenStore {
  @override
  Future<String?> read() async => null;

  @override
  Future<void> write(String token) async {}

  @override
  Future<void> delete() async {}
}

class _RecordingAdapter implements HttpClientAdapter {
  final List<RequestOptions> requests = [];

  @override
  Future<ResponseBody> fetch(
    RequestOptions options,
    Stream<Uint8List>? requestStream,
    Future<void>? cancelFuture,
  ) async {
    requests.add(options);
    return ResponseBody.fromString(
      jsonEncode({'code': 0, 'msg': 'ok', 'data': null}),
      200,
      headers: {
        Headers.contentTypeHeader: [Headers.jsonContentType],
      },
    );
  }

  @override
  void close({bool force = false}) {}
}

void main() {
  group('validateServerUrl', () {
    test('accepts http and https URLs with host', () {
      expect(validateServerUrl('http://127.0.0.1:8080'), isNull);
      expect(validateServerUrl('https://kb.example.com'), isNull);
      expect(validateServerUrl(' https://kb.example.com/api '), isNull);
    });

    test('rejects malformed, non-http(s), or unsafe URLs', () {
      expect(validateServerUrl(''), isNotNull);
      expect(validateServerUrl('   '), isNotNull);
      expect(validateServerUrl('ftp://example.com'), isNotNull);
      expect(validateServerUrl('example.com'), isNotNull);
      expect(validateServerUrl('http://'), isNotNull);
      expect(validateServerUrl('https://example.com/?a=1'), isNotNull);
      expect(validateServerUrl('https://example.com/#x'), isNotNull);
      expect(validateServerUrl('https://example.com/a b'), isNotNull);
    });

    test('normalizeServerUrl trims and strips trailing slashes', () {
      expect(normalizeServerUrl(' https://kb.example.com/ '), 'https://kb.example.com');
      expect(normalizeServerUrl('http://127.0.0.1:8080///'), 'http://127.0.0.1:8080');
      expect(normalizeServerUrl('http://'), 'http://');
    });

    test('release requireHttps rejects cleartext http, debug still allows it', () {
      expect(
        validateServerUrl('http://127.0.0.1:8080', requireHttps: true),
        '发布版本仅支持 HTTPS，请使用 https:// 地址',
      );
      expect(
        validateServerUrl('https://kb.example.com', requireHttps: true),
        isNull,
      );
      expect(
        validateServerUrl('http://127.0.0.1:8080', requireHttps: false),
        isNull,
      );
    });
  });

  group('ServerConfig', () {
    test('persists normalized URL and reloads it', () async {
      final store = _MemoryServerUrlStore();
      final config = ServerConfig(
        defaultUrl: 'http://127.0.0.1:8080',
        store: store,
      );
      expect(config.baseUrl, 'http://127.0.0.1:8080');

      await config.setBaseUrl(' https://kb.example.com/ ');
      expect(config.baseUrl, 'https://kb.example.com');
      expect(store.value, 'https://kb.example.com');

      final reloaded = ServerConfig(
        defaultUrl: 'http://127.0.0.1:8080',
        store: store,
      );
      await reloaded.load();
      expect(reloaded.baseUrl, 'https://kb.example.com');
    });

    test('rejects invalid URL without changing or persisting', () async {
      final store = _MemoryServerUrlStore();
      final config = ServerConfig(
        defaultUrl: 'http://127.0.0.1:8080',
        store: store,
      );

      await expectLater(config.setBaseUrl('ftp://bad'), throwsArgumentError);
      expect(config.baseUrl, 'http://127.0.0.1:8080');
      expect(store.value, isNull);
    });

    test('load ignores invalid persisted value', () async {
      final store = _MemoryServerUrlStore()..value = 'not-a-url';
      final config = ServerConfig(
        defaultUrl: 'http://127.0.0.1:8080',
        store: store,
      );
      await config.load();
      expect(config.baseUrl, 'http://127.0.0.1:8080');
    });

    test('requireHttps rejects http setBaseUrl and ignores persisted http',
        () async {
      final store = _MemoryServerUrlStore()..value = 'http://old.example';
      final config = ServerConfig(
        defaultUrl: 'https://kb.example.com',
        store: store,
        requireHttps: true,
      );
      await config.load();
      expect(config.baseUrl, 'https://kb.example.com');
      await expectLater(
        config.setBaseUrl('http://new.example'),
        throwsArgumentError,
      );
      expect(config.baseUrl, 'https://kb.example.com');
      expect(store.value, 'http://old.example');
    });

    test('requireHttps defaults to kReleaseMode and can be overridden', () {
      expect(ServerConfig(requireHttps: false).requireHttps, isFalse);
      expect(ServerConfig(requireHttps: true).requireHttps, isTrue);
    });
  });

  test('ApiClient uses updated server URL immediately without rebuild', () async {
    final store = _MemoryServerUrlStore();
    final config = ServerConfig(defaultUrl: 'http://api.test', store: store);
    final adapter = _RecordingAdapter();
    final dio = Dio(BaseOptions(baseUrl: 'http://api.test'));
    dio.httpClientAdapter = adapter;
    final client = ApiClient(
      baseUrl: 'http://api.test',
      session: Session(store: _MemoryTokenStore()),
      dio: dio,
      serverConfig: config,
    );

    await client.get('/api/v1/app/me');
    expect(
      adapter.requests.last.uri.toString(),
      'http://api.test/api/v1/app/me',
    );

    await config.setBaseUrl('https://kb.example.com/');
    await client.get('/api/v1/app/me');
    expect(
      adapter.requests.last.uri.toString(),
      'https://kb.example.com/api/v1/app/me',
    );
    expect(store.value, 'https://kb.example.com');
  });
}
