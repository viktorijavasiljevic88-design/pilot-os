"""The official MCP client for the test W01, in a process of its own.

w01_agent_port.py starts this file with a Python that has the package `mcp`
and gives it lines on standard input; it answers with lines on standard
output. Every line is one JSON object.

    PYTHON _mcp_client.py BRIDGE WHERE         WHERE as bench/bridge.py takes it

    in   {"do": "list"}                                    the names of the tools
         {"do": "call", "tool": "run", "arguments": {...}}
    out  {"mcp": "2.4.1"}                                  first of all
         {"connected": ..., "protocol": ..., "server": ...}   initialize is done
         {"tools": [...]}  or  {"text": "...", "error": false}
         {"code": -32602, "message": "..."}                an error of the protocol

It ends when its standard input ends. It knows nothing about Pilot OS: it is
an ordinary MCP client that starts bridge.py, as Claude Code does.
"""

import asyncio
import importlib.metadata
import json
import sys


def say(**what):
    print(json.dumps(what), flush=True)


async def main(bridge, where):
    from mcp import StdioServerParameters
    from mcp.client.client import Client
    from mcp.shared.exceptions import MCPError

    say(mcp=importlib.metadata.version("mcp"))
    server = StdioServerParameters(command=sys.executable, args=[bridge, where])
    loop = asyncio.get_running_loop()
    async with Client(server) as client:
        info = client.server_info
        say(connected=True, protocol=client.protocol_version, server=f"{info.name} {info.version}",
            instructions=client.instructions or "")
        while line := await loop.run_in_executor(None, sys.stdin.readline):
            ask = json.loads(line)
            try:
                if ask["do"] == "list":
                    listed = await client.list_tools()
                    say(tools=[tool.name for tool in listed.tools], more=listed.next_cursor)
                else:
                    result = await client.call_tool(ask["tool"], ask["arguments"])
                    say(text="".join(part.text for part in result.content), error=bool(result.is_error))
            except MCPError as why:
                say(code=why.code, message=why.message)


if __name__ == "__main__":
    asyncio.run(main(*sys.argv[1:]))
