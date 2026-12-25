import 'dart:convert';
import 'dart:typed_data';

import 'package:ai_knowledge/core/api_client.dart';
import 'package:ai_knowledge/core/session.dart';
import 'package:dio/dio.dart';
import 'package:flutter_test/flutter_test.dart';

class _MemoryTokenStore implements TokenStore {
  String? value;

  @override
  Future<String?> read() async => value;

  @override
  Future<void> write(String token) async {
    value = token;
  }

  @override
  Future<void> delete() async {
    value = null;
  }
}

class _FakeAdapter implements HttpClientAdapter {
  _FakeAdapter(this.statusCode, this.body);

  final int statusCode;
  final Object body;
  final List<RequestOptions> requests = [];
  bool failNetwork = false;

  @override
  Future<ResponseBody> fetch(
    RequestOptions options,
    Stream<Uint8List>? requestStream,
    Future<void>? cancelFuture,
  ) async {
    requests.add(options);
    if (failNetwork) {
      throw DioException(
        requestOptions: options,
        type: DioExceptionType.connectionError,
      );
    }
    return ResponseBody.fromString(
      jsonEncode(body),
      statusCode,
      headers: {
        Headers.contentTypeHeader: [Headers.jsonContentType],
      },
    );
  }

  @override
  void close({bool force = false}) {}
}

({ApiClient client, Session session, _MemoryTokenStore store, _FakeAdapter adapter})
_clientFor(int statusCode, Object body) {
  final store = _MemoryTokenStore();
  final session = Session(store: store);
  final adapter = _FakeAdapter(statusCode, body);
  final dio = Dio(BaseOptions(baseUrl: 'http://api.test'));
  dio.httpClientAdapter = adapter;
  final client = ApiClient(
    baseUrl: 'http://api.test',
    session: session,
    dio: dio,
  );
  return (client: client, session: session, store: store, adapter: adapter);
}

void main() {
  test('success envelope returns data', () async {
    final c = _clientFor(200, {
      'code': 0,
      'msg': 'ok',
      'data': {'x': 1},
    });

    final data = await c.client.get('/api/v1/app/me');

    expect(data, {'x': 1});
    expect(c.adapter.requests.single.headers['Authorization'], isNull);
  });

  test('error envelope throws ApiException with code, err, msg and args',
      () async {
    final c = _clientFor(400, {
      'code': 400,
      'msg': '无效的 id',
      'err': 'x',
      'args': {'field': 'id'},
      'data': null,
    });

    await expectLater(
      c.client.get('/api/v1/app/kbs/1'),
      throwsA(
        isA<ApiException>()
            .having((e) => e.code, 'code', 400)
            .having((e) => e.err, 'err', 'x')
            .having((e) => e.msg, 'msg', '无效的 id')
            .having((e) => e.args, 'args', {'field': 'id'}),
      ),
    );
  });

  test('sends Bearer token from session', () async {
    final c = _clientFor(200, {
      'code': 0,
      'msg': 'ok',
      'data': null,
    });
    await c.session.setToken('tok-123');

    await c.client.post('/api/v1/app/auth/logout');

    expect(
      c.adapter.requests.single.headers['Authorization'],
      'Bearer tok-123',
    );
  });

  test('401 clears session and throws ApiException', () async {
    final c = _clientFor(401, {
      'code': 401,
      'msg': '未登录',
      'err': 'auth.unauthorized',
      'data': null,
    });
    await c.session.setToken('tok-123');
    c.session.switchOrg('42');
    expect(c.session.isAuthenticated, isTrue);

    await expectLater(
      c.client.get('/api/v1/app/me'),
      throwsA(
        isA<ApiException>()
            .having((e) => e.code, 'code', 401)
            .having((e) => e.err, 'err', 'auth.unauthorized'),
      ),
    );

    expect(c.session.token, isNull);
    expect(c.session.currentOrgId, isNull);
    expect(c.session.isAuthenticated, isFalse);
    expect(c.store.value, isNull);
  });

  test('network failure throws ApiException with code 0 and keeps session',
      () async {
    final c = _clientFor(200, {'code': 0, 'data': null});
    c.adapter.failNetwork = true;
    await c.session.setToken('tok-123');

    await expectLater(
      c.client.get('/api/v1/app/me'),
      throwsA(isA<ApiException>().having((e) => e.code, 'code', 0)),
    );
    expect(c.session.token, 'tok-123');
  });
}
