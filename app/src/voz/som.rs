//! Abre o áudio que o cliente mandou: 16 mil amostras por segundo, um canal, que é o que o modelo escuta.

use std::io::Cursor;

use anyhow::{Context, Result, ensure};
use opus_decoder::OpusDecoder;
use symphonia::core::codecs::audio::well_known::CODEC_ID_OPUS;
use symphonia::core::errors::Error;
use symphonia::core::formats::TrackType;
use symphonia::core::io::MediaSourceStream;

pub const TAXA: usize = 16_000;
const MINUTOS: usize = 15;
/// O maior pacote Opus tem 120 ms.
const PACOTE: usize = TAXA * 120 / 1000;

/// Ogg/Opus é o que o WhatsApp grava. MP3, M4A e WAV servem para arquivos que a pessoa juntou.
pub fn abrir(bytes: Vec<u8>) -> Result<Vec<f32>> {
    let fonte = MediaSourceStream::new(Box::new(Cursor::new(bytes)), Default::default());
    let mut arquivo = symphonia::default::get_probe()
        .probe(&Default::default(), fonte, Default::default(), Default::default())
        .map_err(|_| anyhow::anyhow!("o arquivo não é um áudio que o app conheça"))?;
    let trilha = arquivo.default_track(TrackType::Audio).context("o arquivo não tem som")?;
    let id = trilha.id;
    let dados = trilha.codec_params.as_ref().and_then(|p| p.audio()).context("o arquivo não tem som")?.clone();
    let mut amostras: Vec<f32> = vec![];
    let curto = |n: usize, taxa: usize| ensure_curto(n, taxa);

    if dados.codec == CODEC_ID_OPUS {
        let mut leitor = OpusDecoder::new(TAXA as u32, 1)?;
        let mut pacote = vec![0.0; PACOTE];
        while let Some(p) = proximo(&mut *arquivo) {
            // Um pedaço estragado não derruba o resto.
            if p.track_id == id && let Ok(n) = leitor.decode_float(&p.data, &mut pacote, false) {
                amostras.extend_from_slice(&pacote[..n]);
                curto(amostras.len(), TAXA)?;
            }
        }
        return Ok(amostras);
    }

    let mut leitor = symphonia::default::get_codecs()
        .make_audio_decoder(&dados, &Default::default())
        .map_err(|_| anyhow::anyhow!("o app não conhece o formato desse áudio"))?;
    let (mut taxa, mut entrelacadas) = (0, vec![]);
    while let Some(p) = proximo(&mut *arquivo) {
        if p.track_id != id {
            continue;
        }
        match leitor.decode(&p) {
            Ok(som) => {
                let canais = som.spec().channels().count().max(1);
                taxa = som.spec().rate() as usize;
                entrelacadas.resize(som.samples_interleaved(), 0.0f32);
                som.copy_to_slice_interleaved(&mut entrelacadas);
                amostras.extend(entrelacadas.chunks_exact(canais).map(|q| q.iter().sum::<f32>() / canais as f32));
                curto(amostras.len(), taxa)?;
            }
            Err(Error::DecodeError(_)) => {}
            Err(_) => break,
        }
    }
    Ok(converter(&amostras, taxa))
}

fn ensure_curto(n: usize, taxa: usize) -> Result<()> {
    ensure!(n <= taxa * 60 * MINUTOS, "o áudio tem mais de {MINUTOS} minutos");
    Ok(())
}

/// Um arquivo cortado termina antes, e o que veio até ali vale.
fn proximo(arquivo: &mut dyn symphonia::core::formats::FormatReader) -> Option<symphonia::core::packet::Packet> {
    arquivo.next_packet().ok().flatten()
}

/// Média do trecho que cada amostra nova cobre: corta os agudos que virariam ruído.
fn converter(de: &[f32], taxa: usize) -> Vec<f32> {
    if taxa == TAXA || taxa == 0 || de.is_empty() {
        return de.to_vec();
    }
    let passo = taxa as f64 / TAXA as f64;
    (0..(de.len() as f64 / passo) as usize)
        .map(|i| {
            let (a, b) = ((i as f64 * passo) as usize, ((i + 1) as f64 * passo).ceil() as usize);
            let trecho = &de[a.min(de.len() - 1)..b.clamp(a + 1, de.len()).max(a.min(de.len() - 1) + 1)];
            trecho.iter().sum::<f32>() / trecho.len() as f32
        })
        .collect()
}

#[cfg(test)]
mod testes {
    use super::*;

    fn wav(taxa: u32, canais: u16, amostras: &[i16]) -> Vec<u8> {
        let dados = amostras.len() as u32 * 2;
        let mut b = b"RIFF".to_vec();
        b.extend((36 + dados).to_le_bytes());
        b.extend(b"WAVEfmt \x10\0\0\0\x01\0");
        b.extend(canais.to_le_bytes());
        b.extend(taxa.to_le_bytes());
        b.extend((taxa * u32::from(canais) * 2).to_le_bytes());
        b.extend((canais * 2).to_le_bytes());
        b.extend(16u16.to_le_bytes());
        b.extend(b"data");
        b.extend(dados.to_le_bytes());
        b.extend(amostras.iter().flat_map(|a| a.to_le_bytes()));
        b
    }

    #[test]
    fn abre_o_do_whatsapp_e_o_wav() {
        let som = abrir(include_bytes!("../../testes/audio.ogg").to_vec()).unwrap();
        let segundos = som.len() as f32 / TAXA as f32;
        assert!((3.0..10.0).contains(&segundos), "{segundos}");
        assert!(som.iter().any(|a| a.abs() > 0.1));

        // Um segundo em estéreo, com os lados iguais.
        let som = abrir(wav(48_000, 2, &[8192; 96_000])).unwrap();
        assert!((TAXA - 50..=TAXA).contains(&som.len()), "{}", som.len());
        assert!(som.iter().all(|a| (a - 0.25).abs() < 0.001));
        assert_eq!(converter(&[0.5; 8_000], 8_000).len(), TAXA);
    }

    #[test]
    fn recusa_o_que_nao_e_audio_e_o_que_e_longo() {
        assert!(abrir(b"isto nao e um audio, e um texto qualquer".to_vec()).is_err());
        assert!(abrir(vec![]).is_err());
        let longo = abrir(wav(8_000, 1, &vec![0; 8_000 * 60 * 16])).unwrap_err().to_string();
        assert!(longo.contains("15 minutos"), "{longo}");
        // Cortado no meio, vale o começo.
        let inteiro = include_bytes!("../../testes/audio.ogg");
        assert!(!abrir(inteiro[..inteiro.len() / 2].to_vec()).unwrap().is_empty());
    }
}
