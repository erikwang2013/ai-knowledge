import 'package:dio/dio.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'server_config.dart';
import 'session.dart';

export 'server_config.dart' show defaultApiBaseUrl;

class ApiException implements Exception {
  const ApiException(this.code, this.err, this.msg, [this.args]);

  final int code;
  final String? err;
  final String msg;
  final Object? args;

  @override
  String toString() => 'ApiException($code, err: $err, msg: $msg)';
}

class ApiClient {
  ApiClient({
    required String baseUrl,
    required this.session,
    Dio? dio,
    ServerConfig? serverConfig,
  })  : _serverConfig = serverConfig,
        _dio = dio ??
            Dio(
              BaseOptions(
                baseUrl: baseUrl,
                connectTimeout: const Duration(seconds: 10),
                receiveTimeout: const Duration(seconds: 20),
              ),
            );

  final Session session;
  final Dio _dio;
  final ServerConfig? _serverConfig;

  Future<Object?> get(String path, {Map<String, dynamic>? queryParameters}) =>
      _request(() => _dio.get<dynamic>(
            path,
            queryParameters: queryParameters,
            options: _options(),
          ));

  Future<Object?> post(String path, {Object? data}) => _request(
        () => _dio.post<dynamic>(path, data: data, options: _options()),
      );

  Future<Object?> put(String path, {Object? data}) => _request(
        () => _dio.put<dynamic>(path, data: data, options: _options()),
      );

  Future<Object?> delete(String path, {Object? data}) => _request(
        () => _dio.delete<dynamic>(path, data: data, options: _options()),
      );

  Future<Object?> postMultipart(String path, FormData formData) => _request(
        () => _dio.post<dynamic>(path, data: formData, options: _options()),
      );

  Options _options() {
    final token = session.token;
    return Options(
      headers: {
        if (token != null && token.isNotEmpty) 'Authorization': 'Bearer $token',
      },
    );
  }

  Future<Object?> _request(Future<Response<dynamic>> Function() send) async {
    final config = _serverConfig;
    if (config != null) {
      // 运行时改地址立即生效，不需要重建 ApiClient 或重启应用。
      _dio.options.baseUrl = config.baseUrl;
    }
    Response<dynamic> response;
    try {
      response = await send();
    } on DioException catch (e) {
      final failed = e.response;
      if (failed == null) {
        throw const ApiException(0, null, '网络错误，请检查网络后重试');
      }
      response = failed;
    }
    return _unwrap(response);
  }

  Future<Object?> _unwrap(Response<dynamic> response) async {
    final status = response.statusCode ?? 0;
    final raw = response.data;
    final envelope = raw is Map ? Map<String, dynamic>.from(raw) : null;
    final rawCode = envelope?['code'];
    final envelopeCode = rawCode is num ? rawCode.toInt() : null;
    final unauthorized = status == 401 || envelopeCode == 401;
    if (unauthorized) {
      await session.clear();
    }
    final code = unauthorized ? 401 : (envelopeCode ?? status);
    if (envelope == null) {
      throw ApiException(code == 0 ? 500 : code, null, '请求失败 ($status)');
    }
    if (code == 0) {
      return envelope['data'];
    }
    final msg = envelope['msg']?.toString() ?? '';
    var err = envelope['err'] as String?;
    if (code == 401 && err == null) err = 'auth.unauthorized';
    throw ApiException(
      code,
      err,
      msg.isEmpty ? '请求失败 ($code)' : msg,
      envelope['args'],
    );
  }
}

final apiClientProvider = Provider<ApiClient>(
  (ref) => ApiClient(
    baseUrl: defaultApiBaseUrl,
    session: ref.watch(sessionProvider),
    serverConfig: ref.watch(serverConfigProvider),
  ),
);
