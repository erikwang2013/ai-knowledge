import 'dart:typed_data';

import 'package:ai_knowledge/core/api_client.dart';
import 'package:ai_knowledge/core/session.dart';
import 'package:dio/dio.dart';

class RecordedForm {
  RecordedForm(this.path, this.fields, this.files);

  final String path;
  final Map<String, String> fields;
  final Map<String, Uint8List> files;
}

class ApiCall {
  ApiCall(this.method, this.path, {this.query, this.data});

  final String method;
  final String path;
  final Map<String, dynamic>? query;
  final Object? data;
}

typedef ApiHandler = Future<Object?> Function(
  String method,
  String path,
  Object? data,
);

class FakeApiClient implements ApiClient {
  @override
  Session get session => throw UnimplementedError();

  final List<RecordedForm> multipart = [];
  final List<ApiCall> calls = [];

  Future<Object?> Function(RecordedForm form)? onPreprocess;
  Future<Object?> Function(RecordedForm form)? onChunk;
  ApiHandler? onCall;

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
    final recorded = RecordedForm(path, fields, files);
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
    calls.add(ApiCall(method, path, query: queryParameters, data: data));
    final handler = onCall;
    if (handler == null) throw StateError('unexpected $method $path');
    return handler(method, path, data);
  }
}
