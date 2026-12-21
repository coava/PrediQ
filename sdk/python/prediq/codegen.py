"""Generate Rust and C# expressions from validated portable queries."""
from .native import offline


def rust(request):
    return offline("codegen", language="rust", query=request)


def csharp(request):
    return offline("codegen", language="csharp", query=request)


def rust_projected(request):
    return offline("codegen", language="rust_projected", query=request)


def csharp_projected(request):
    return offline("codegen", language="csharp_projected", query=request)
