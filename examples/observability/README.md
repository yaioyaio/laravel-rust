# Laravel Rust 로그와 트레이스 연동 예제

Laravel Rust가 `GET /api/items/{id}` 요청의 서버 스팬과 기존 `Log::info` 이벤트를 OpenTelemetry Collector로 보냅니다. Collector는 트레이스를 Tempo로, 로그를 Loki로 전달합니다. Grafana Explore에서는 같은 `trace_id`로 두 신호를 함께 확인할 수 있습니다.

이 예제는 독립 Cargo 프로젝트입니다. 클라이언트가 보낸 유효한 `traceparent`를 이어받으며, 관측 범위는 HTTP 핸들러가 응답 객체를 반환할 때까지입니다. `http.route` 값에는 등록된 라우트 템플릿만 들어갑니다. OTLP 로그는 샘플의 고정 메시지로 한정하고 메서드, 라우트 템플릿, 상태 코드 중심으로 스팬을 구성합니다.

## 실행

Rust 1.89 이상과 Docker Compose v2가 필요합니다. 예제 디렉터리에서 실행합니다.

```sh
cd examples/observability
cargo build --locked
LARAVEL_OBS_GRAFANA_ROLE=Editor docker compose --env-file /dev/null up -d
cargo run --locked -- --otel
```

Compose는 `127.0.0.1`에만 포트를 공개합니다. 샘플 앱은 `18080`, Grafana는 `13000`, Loki는 `13100`, Tempo는 `13200`, Collector OTLP/HTTP는 `14318`을 사용합니다. Grafana의 기본 익명 역할은 `Viewer`입니다. 위 실행 명령은 로컬 예제에서 Explore를 열 수 있도록 `Editor`를 지정합니다. `--otel` 옵션을 생략하면 일반 HTTP 응답과 표준 오류 로그를 확인할 수 있습니다.

기본 포트가 사용 중이면 앱에 `--port`를 전달할 수 있습니다. Collector 포트는 Compose의 `LARAVEL_OBS_OTLP_PORT`와 앱의 `--otlp-port`에 같은 값을 사용합니다. 다른 Compose 공개 포트는 `LARAVEL_OBS_GRAFANA_PORT`, `LARAVEL_OBS_LOKI_PORT`, `LARAVEL_OBS_TEMPO_PORT`로 지정할 수 있습니다.

## 같은 요청의 스팬과 로그 조회

다른 터미널에서 합성 요청을 한 번 보냅니다.

```sh
curl -fsS --max-time 3 \
  -H 'traceparent: 00-11111111111111111111111111111111-aaaaaaaaaaaaaaaa-01' \
  http://127.0.0.1:18080/api/items/42
```

1. Grafana Explore의 Tempo 데이터 소스에서 트레이스 ID `11111111111111111111111111111111`을 조회합니다. 스팬 이름은 `GET /api/items/{id}`입니다.
2. 스팬의 **Logs for this span**으로 Loki에서 대응 로그를 엽니다. Loki에서 직접 검색할 때는 아래 LogQL을 사용합니다.
3. Loki 로그 상세에서 **Trace ID** 링크를 열면 같은 Tempo 트레이스로 돌아갑니다.

```logql
{service_name="laravel-rust-observability"} | trace_id="11111111111111111111111111111111"
```

종료하려면 앱 터미널에서 `Ctrl+C`를 누른 뒤 예제 디렉터리에서 다음 명령을 실행합니다. 예제 데이터는 크기가 제한된 임시 파일 시스템에 두므로 컨테이너 종료 시 사라집니다.

```sh
docker compose --env-file /dev/null down --timeout 4
```

## 로컬 확인

```sh
cargo fmt --check
cargo clippy --locked --all-targets
cargo test --locked
python3 smoke.py
```

`smoke.py`는 빈 루프백 포트와 별도 Compose 프로젝트를 사용합니다. Tempo·Loki의 상관관계, Grafana Explore 접근과 두 데이터 소스의 프록시 조회 및 링크 설정, 정상 종료 시 플러시, Collector 중단 시 앱 응답을 HTTP 요청으로 확인합니다. 실행이 성공하거나 실패하거나 중단되면 스크립트가 해당 프로젝트의 컨테이너를 정리하고 잔여 개수를 확인합니다.

샘플 내보내기 큐의 상한은 신호당 256개, 배치 전송 크기는 64개입니다. 전송 시간 제한은 2초이며 대기열이 가득 차면 새 원격 레코드가 유실될 수 있습니다. 기존 표준 오류 로그 채널은 계속 동작합니다.
