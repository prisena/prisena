#[path="%ORIGINAL_JSON%"]
mod json;
#[path="%CORPUS%"]
mod oracle_corpus;
fn main(){
    let limits=json::JsonLimits{max_input_bytes:1024*1024,max_depth:32,max_nodes:32768,max_string_bytes:256*1024,max_total_string_bytes:1024*1024,max_container_items:8192,max_total_container_items:32768,max_number_bytes:64,max_work_steps:32*1024*1024};
    let mut hash=0xcbf2_9ce4_8422_2325u64;let mut count=0;
    oracle_corpus::each_case(|bytes|{let mut checks=0;let result=json::preflight(bytes,&limits,||{checks+=1;Ok::<_,()>(())});
        let result=format!("{result:?}");oracle_corpus::fingerprint(&mut hash,bytes);oracle_corpus::fingerprint(&mut hash,result.as_bytes());oracle_corpus::fingerprint(&mut hash,&(checks as u64).to_le_bytes());
        println!("{count}\t{result}\t{checks}");count+=1;
    });eprintln!("{count} {hash:016x}");
}
