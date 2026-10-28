"""Static arithmetic from selected production constructors. No protocol execution.
The `cost` is cumulative requested Layout bytes in one constructor tree, so it
also upper-bounds simultaneous old/new/child/intermediate backing allocations.
Non-DER crypto, chrono, owner frames, callbacks and replies are separate rows.
"""
from dataclasses import dataclass
from pathlib import Path
import json
@dataclass(frozen=True)
class Value:
    length: int
    cost: int

def tlv_len(n):return n+2 if n<128 else n+2+(n.bit_length()+7)//8
# der::tlv calls Vec::with_capacity(content.len()+6), without growth for these u32-sized values.
def primitive(n):return Value(tlv_len(n),n+6)
def field(v):return Value(tlv_len(v.length),v.cost+v.length+6)
def cons(parts,slot_bytes=0):
    n=sum(v.length for v in parts)
    # exact child concat then tlv; original child extents remain covered by their costs.
    return Value(tlv_len(n),sum(v.cost for v in parts)+2*n+6+slot_bytes)
def integer(payload=5):return primitive(payload)
def owned_raw(n):return Value(n,n)
def sequence(parts,slot_bytes=0):return cons(parts,slot_bytes)
def principal(components=8):
    # Deliberately ignore the tighter combined canonical1024 bound.
    text=[primitive(255) for _ in range(components)]
    return sequence([field(integer(4)),field(sequence(text,components*24))])
def flags():
    # flags32 vec![0u8] 1-byte backing, then extend to5 grows to8.
    v=primitive(5);return Value(v.length,v.cost+1+8)
def time():
    # Only final DER allocation here: chrono formatting scratch is a separate row.
    return primitive(15)
def push_slots(initial,count,size=24):
    cap=initial;total=cap
    while cap<count:cap=max(cap*2,4);total+=cap
    return total*size

def request_body(as_request):
    fields=[field(flags())]
    if as_request:fields.append(field(principal()))
    fields += [field(primitive(255)),field(principal(2 if as_request else 8)),field(time()),field(integer(4)),field(sequence([integer(1)],24))]
    return sequence(fields,push_slots(1,len(fields)))
def encrypted(n):return sequence([field(integer(1)),field(primitive(n))])
def authenticator():
    fields=[field(integer(1)),field(primitive(255)),field(principal()),field(sequence([field(integer(1)),field(primitive(24))])),field(integer(3)),field(time())]
    return cons([sequence(fields,push_slots(3,len(fields)))])
def ap_req(ticket,encauth):
    return cons([sequence([field(integer(1)),field(integer(1)),field(flags()),field(owned_raw(ticket)),field(encrypted(encauth))])])
def pa_data(values):
    return sequence([sequence([field(integer(4)),field(primitive(n))]) for n in values],len(values)*24)
def request(body,pa_values):
    parts=[field(integer(1)),field(integer(1))]
    if pa_values:parts.append(field(pa_data(pa_values)))
    parts.append(field(body))
    return cons([sequence(parts,push_slots(2,len(parts)))])

ts=sequence([field(time()),field(integer(3))]);ts_cipher=ts.length+40;ts_enc=encrypted(ts_cipher)
as_body=request_body(True);as_req=request(as_body,[ts_enc.length,4096,0])
auth=authenticator();encauth=auth.length+40;ap=ap_req(65536,encauth);tgs_body=request_body(False);tgs_req=request(tgs_body,[ap.length])
# An input value to a later encoder is borrowed, so prebuilt construction costs
# are added once outside that later tree rather than included twice in length.
report={
 'kind':'static requested-layout upper arithmetic; not execution or observed allocation',
 'architecture':'64-bit, String/Vec header24, u32-length input domain',
 'conditions':['typed-slot size24 must be compile-asserted for selected target','std exact with_capacity/clone/concat and push growth source matched Rust1.98.1','no provider runtime invoked','chrono/crypto/caller wrappers and error source rows separate'],
 'as_timestamp_plain':ts.__dict__,
 'as_timestamp_cipher_payload_capacity':ts_cipher,
 'as_timestamp_encrypted_data':ts_enc.__dict__,
 'as_request_body':as_body.__dict__,
 'as_request_tree':as_req.__dict__,
 'as_full_der_constructor_cumulative_bytes':ts.cost+ts_enc.cost+as_req.cost,
 'tgs_authenticator':auth.__dict__,
 'tgs_encrypted_authenticator_payload_capacity':encauth,
 'tgs_ap_req':ap.__dict__,
 'tgs_request_body':tgs_body.__dict__,
 'tgs_request_tree':tgs_req.__dict__,
 'tgs_full_der_constructor_cumulative_bytes':auth.cost+ap.cost+tgs_req.cost,
 'notes':['TGS worst-field inputs intentionally exceed the complete64KiB request limit; using these impossible simultaneous maxima is a safe upper for admitted combinations.','No lower Working quote is selected by this arithmetic alone.']}
p=Path(__file__).with_name('der-requested-layout-upper.json');p.write_text(json.dumps(report,indent=2)+'\n');print(json.dumps(report,indent=2))
