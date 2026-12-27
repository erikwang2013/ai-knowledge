import 'package:flutter/material.dart';
import 'package:flutter_riverpod/flutter_riverpod.dart';

import 'core/copyright.dart';
import 'core/router.dart';
import 'core/server_config.dart';
import 'core/session.dart';

void main() async {
  WidgetsFlutterBinding.ensureInitialized();
  final session = Session();
  final serverConfig = ServerConfig();
  await Future.wait([session.load(), serverConfig.load()]);
  runApp(
    ProviderScope(
      overrides: [
        sessionProvider.overrideWithValue(session),
        serverConfigProvider.overrideWithValue(serverConfig),
      ],
      child: const AiKnowledgeApp(),
    ),
  );
}

class AiKnowledgeApp extends ConsumerWidget {
  const AiKnowledgeApp({super.key});

  @override
  Widget build(BuildContext context, WidgetRef ref) {
    final router = ref.watch(routerProvider);
    return MaterialApp.router(
      title: 'AI 知识库',
      theme: ThemeData(colorSchemeSeed: Colors.indigo, useMaterial3: true),
      routerConfig: router,
      builder: (context, child) => Stack(
        children: [
          ?child,
          Positioned(
            left: 0,
            top: 0,
            child: Offstage(
              child: Text(copyrightNotice(), key: const Key('wm_mark')),
            ),
          ),
        ],
      ),
    );
  }
}
