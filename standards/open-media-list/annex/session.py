"""Serve trusted local applications over pipes. One JSON argument vector per line."""
import contextlib
import json
import sys

import recover


def serve(incoming, outgoing):
    cli = recover.parser()
    for line in incoming:
        result = dict(published=False)
        try:
            args = json.loads(line)
            recover.need(isinstance(args,list) and all(isinstance(x,str) for x in args)
                         and args and args[0] in ('plan','recover'), 'Expected plan or recover arguments')
            with contextlib.redirect_stdout(sys.stderr):
                request = cli.parse_args(args)
            recover.execute(request, result)
            result['ok'] = True
        except (ValueError, OSError, recover.subprocess.TimeoutExpired, ImportError, SystemExit) as exc:
            result.update(ok=False, error='Invalid arguments' if isinstance(exc,SystemExit) else str(exc))
        print(json.dumps(result, separators=(',',':')), file=outgoing, flush=True)


if __name__ == '__main__':
    if len(sys.argv) != 1:
        sys.exit('Usage: oml session < trusted-requests.jsonl')
    serve(sys.stdin, sys.stdout)
